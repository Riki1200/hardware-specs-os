use std::sync::mpsc::{Receiver, channel};

use cpui::{IconName, Ui, t};

use super::HwApp;
use super::cards::section_title;
use super::layout::Responsive;
use super::theme;
use super::widgets::{bar, icon_chip};
use crate::bench::{self, Event, Run, Test, Unit};
use crate::format;
use crate::i18n;
use crate::scan::Scan;

#[derive(Default)]
pub struct BenchState {
    pub running: Option<Receiver<Event>>,
    pub current: Option<Test>,
    pub scores: Vec<(Test, f64)>,
    pub error: Option<String>,
    pub history: Vec<Run>,
}

pub const fn test_icon(test: Test) -> IconName {
    match test {
        Test::CpuSingle => IconName::Cpu,
        Test::CpuMulti => IconName::Modules,
        Test::Memory => IconName::Layers,
        Test::DiskWrite | Test::DiskRead => IconName::HardDrive,
    }
}

const fn test_color(test: Test) -> cpui::Color {
    match test {
        Test::CpuSingle | Test::CpuMulti => theme::CPU,
        Test::Memory => theme::MEMORY,
        Test::DiskWrite | Test::DiskRead => theme::STORAGE,
    }
}

pub fn score_text(test: Test, score: f64) -> String {
    match test.unit() {
        Unit::Points => format!("{score:.0}"),
        Unit::BytesPerSecond => format::rate(score),
    }
}

impl HwApp {
    pub(super) fn start_benchmark(&mut self, ui: &mut Ui<'_>) {
        if self.bench.running.is_some() {
            return;
        }
        let (sender, receiver) = channel();
        let waker = ui.waker();
        std::thread::spawn(move || {
            bench::run_all(&bench::scratch_dir(), &bench::FULL, &|event| {
                let _ = sender.send(event);
                waker.wake();
            });
        });
        self.bench.running = Some(receiver);
        self.bench.scores.clear();
        self.bench.error = None;
        self.bench.current = None;
    }

    pub(super) fn poll_benchmark(&mut self, ui: &mut Ui<'_>) {
        let Some(receiver) = &self.bench.running else {
            return;
        };
        let events: Vec<Event> = receiver.try_iter().collect();
        for event in events {
            match event {
                Event::Started(test) => self.bench.current = Some(test),
                Event::Finished(test, score) => self.bench.scores.push((test, score)),
                Event::Failed(error) => self.bench.error = Some(error),
                Event::Done => {
                    self.bench.running = None;
                    self.bench.current = None;
                    if !self.bench.scores.is_empty() {
                        self.bench.history.push(Run { date: format::now(), scores: self.bench.scores.clone() });
                        if let Err(error) = bench::save(&self.bench.history) {
                            ui.toast(t!("toast-bench-failed")).description(error.to_string()).danger();
                        }
                    }
                    ui.toast(t!("toast-bench-done")).success();
                }
            }
        }
        if self.bench.running.is_some() {
            ui.request_repaint();
        }
    }

    pub(super) fn benchmark(&mut self, ui: &mut Ui<'_>, _scan: &Scan) {
        let running = self.bench.running.is_some();
        let mut start = false;
        ui.card().children(|ui| {
            ui.row().w_fill().gap(14).items_center().children(|ui| {
                icon_chip(ui, IconName::Rocket, theme::ACCENT, 20.0);
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.text(t!("bench-title")).font_semibold().selectable();
                    ui.text(t!("bench-intro")).text_sm().muted().selectable();
                });
                let label = if self.bench.history.is_empty() { "bench-run" } else { "bench-again" };
                start = ui.button(t!(label)).icon(IconName::Play).primary().loading(running).disabled(running).clicked();
            });
            if let Some(error) = &self.bench.error {
                ui.alert(error).title(t!("bench-disk-failed")).danger();
            }
        });
        if start {
            self.start_benchmark(ui);
        }

        let previous = if running { self.bench.history.last() } else { self.bench.history.iter().rev().nth(1) };
        let latest = if running || !self.bench.scores.is_empty() { None } else { self.bench.history.last() };
        ui.fit_grid(420.0).w_fill().gap(16).children(|ui| {
            for test in Test::ALL {
                let score =
                    self.bench.scores.iter().find(|(t, _)| *t == test).map(|(_, s)| *s).or_else(|| latest.and_then(|r| r.score(test)));
                let best = bench::best(&self.bench.history, test);
                let before = previous.and_then(|r| r.score(test));
                let active = self.bench.current == Some(test) && running;
                ui.key(("bench", test.id()), |ui| test_card(ui, test, score, best, before, active));
            }
        });

        if self.bench.history.len() > 1 {
            section_title(ui, t!("bench-history"));
            ui.card().children(|ui| {
                for run in self.bench.history.iter().rev().take(8) {
                    ui.row().w_fill().gap(16).items_center().children(|ui| {
                        ui.text(&run.date).text_sm().mono().w(150).selectable();
                        for test in Test::ALL {
                            let value = run.score(test).map_or_else(|| "—".to_string(), |s| score_text(test, s));
                            ui.row().gap(6).items_center().w_fill().children(|ui| {
                                ui.icon(test_icon(test)).size(13).text_color(test_color(test));
                                ui.text(value).text_sm().truncate().selectable();
                            });
                        }
                    });
                }
            });
        }
    }
}

fn test_card(ui: &mut Ui<'_>, test: Test, score: Option<f64>, best: Option<f64>, before: Option<f64>, active: bool) {
    let color = test_color(test);
    ui.card().children(|ui| {
        ui.row().w_fill().gap(12).items_center().children(|ui| {
            icon_chip(ui, test_icon(test), color, 16.0);
            ui.column().w_fill().gap(1).children(|ui| {
                ui.text(i18n::text(&format!("bench-{}", test.id()))).font_semibold().selectable();
                ui.text(i18n::text(&format!("bench-{}.description", test.id()))).text_sm().muted().line_clamp(2).w_fill().selectable();
            });
            if active {
                ui.spinner();
            }
        });
        match score {
            Some(score) => {
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    ui.text(score_text(test, score)).text_size(26).font_bold().text_color(color).selectable();
                    if test.unit() == Unit::Points {
                        ui.text(t!("bench-points")).text_sm().muted().selectable();
                    }
                    ui.spacer();
                    if let Some(before) = before {
                        let change = bench::change(score, before);
                        let text = format!("{:+.0}%", change * 100.0);
                        let badge = ui.badge(t!("bench-vs-previous", change = text.as_str()));
                        if change > 0.03 {
                            drop(badge.success());
                        } else if change < -0.03 {
                            drop(badge.danger());
                        }
                    }
                });
                let top = best.unwrap_or(score).max(score);
                bar(ui, &format!("bench-{}", test.id()), (score / top) as f32, color);
                if let Some(best) = best {
                    ui.text(t!("bench-best", score = score_text(test, best))).text_sm().muted().selectable();
                }
            }
            None => {
                let message = if active { "bench-running" } else { "bench-not-run" };
                ui.text(t!(message)).text_sm().muted().selectable();
            }
        }
    });
}
