use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{self, ComboBox, Context, Ui};
use falcon_pdf::print::{
    self, Destination, Options, Orientation, PAPERS, Pages, Printer, SizeMode,
};

use super::Open;
use crate::locale::{tr, trf};

#[derive(PartialEq)]
enum PageChoice {
    All,
    Current,
    Range,
}

pub(super) struct Dialog {
    source: PathBuf,
    password: Option<String>,
    title: String,
    suggested_name: String,
    layers: Option<Vec<bool>>,
    count: usize,
    current: usize,
    pages: PageChoice,
    range: String,
    paper: usize,
    orientation: Orientation,
    size: SizeMode,
    copies: u32,
    discovery: Option<Receiver<Vec<Printer>>>,
    printers: Vec<Printer>,
    printer: Option<usize>,
    job: Option<Receiver<falcon_pdf::Result<()>>>,
    error: Option<String>,
}

impl Dialog {
    fn open(ctx: &Context, doc: &Open, path: PathBuf, name: &str) -> Self {
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        let discovery = std::thread::Builder::new()
            .name("pdf-printers".into())
            .spawn(move || {
                let _ = tx.send(print::printers());
                wake.request_repaint();
            })
            .ok()
            .map(|_| rx);
        let paper = doc
            .sizes
            .get(doc.current)
            .and_then(|&(w, h)| print::matching_paper((f64::from(w), f64::from(h))))
            .unwrap_or(0);
        let stem = Path::new(name)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(name);
        Self {
            source: path,
            password: doc.info.password.clone(),
            title: doc.info.pdf.title.clone().unwrap_or_else(|| name.into()),
            suggested_name: format!("{stem} (print).pdf"),
            layers: doc.layers.chosen().map(<[bool]>::to_vec),
            count: doc.count(),
            current: doc.current,
            pages: PageChoice::All,
            range: String::new(),
            paper,
            orientation: Orientation::Auto,
            size: SizeMode::Shrink,
            copies: 1,
            discovery,
            printers: Vec::new(),
            printer: None,
            job: None,
            error: None,
        }
    }

    fn draw(&mut self, ctx: &Context) -> Action {
        match self.discovery.as_ref().map(Receiver::try_recv) {
            Some(Ok(printers)) => {
                self.printers = printers;
                self.discovery = None;
            }
            Some(Err(TryRecvError::Disconnected)) => self.discovery = None,
            _ => {}
        }
        match self.job.as_ref().map(Receiver::try_recv) {
            Some(Ok(Ok(()))) => return Action::Done,
            Some(Ok(Err(e))) => {
                self.error = Some(e.to_string());
                self.job = None;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.error = Some(tr("The print job stopped.").into());
                self.job = None;
            }
            _ => {}
        }

        let busy = self.job.is_some();
        let modal = egui::Modal::new(egui::Id::unique("pdf-print-dialog")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(egui::RichText::new(tr("Print PDF")).size(15.0));
            ui.add_space(8.0);
            ui.add_enabled_ui(!busy, |ui| self.controls(ui));
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Preparing Print Job…"));
                });
            }
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let submit = if self.printer.is_some() {
                    tr("Print")
                } else {
                    tr("Save as PDF")
                };
                if ui.add_enabled(!busy, egui::Button::new(submit)).clicked() {
                    self.start_job(ctx);
                }
                ui.add_enabled(!busy, egui::Button::new(tr("Cancel")))
                    .clicked()
            })
            .inner
        });
        if !busy && (modal.inner || modal.should_close()) {
            return Action::Cancel;
        }
        Action::KeepOpen
    }

    fn controls(&mut self, ui: &mut Ui) {
        egui::Grid::new("pdf-print-settings")
            .num_columns(2)
            .spacing([14.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr("Destination"));
                let printer = self
                    .printer
                    .and_then(|index| self.printers.get(index))
                    .map_or(tr("Save as PDF"), printer_name);
                ComboBox::from_id_salt("pdf-print-destination")
                    .selected_text(printer)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.printer, None, tr("Save as PDF"));
                        for (index, printer) in self.printers.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.printer,
                                Some(index),
                                printer_name(printer),
                            );
                        }
                        if self.discovery.is_some() {
                            ui.label(tr("Looking for Printers…"));
                        }
                    });
                ui.end_row();

                ui.label(tr("Pages"));
                let mut focus_range = false;
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.pages, PageChoice::All, tr("All Pages"));
                    ui.selectable_value(&mut self.pages, PageChoice::Current, tr("Current Page"));
                    focus_range = ui
                        .selectable_value(&mut self.pages, PageChoice::Range, tr("Range"))
                        .clicked();
                });
                ui.end_row();
                if self.pages == PageChoice::Range {
                    let label = ui.label(tr("Page Range"));
                    let field = ui
                        .add(egui::TextEdit::singleline(&mut self.range).hint_text("1, 3-5"))
                        .labelled_by(label.id);
                    if focus_range {
                        field.request_focus();
                    }
                    ui.end_row();
                }

                ui.label(tr("Paper Size"));
                ComboBox::from_id_salt("pdf-print-paper")
                    .selected_text(PAPERS[self.paper].0)
                    .show_ui(ui, |ui| {
                        for (index, (label, _)) in PAPERS.iter().enumerate() {
                            ui.selectable_value(&mut self.paper, index, *label);
                        }
                    });
                ui.end_row();

                ui.label(tr("Orientation"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.orientation, Orientation::Auto, tr("Auto"));
                    ui.selectable_value(
                        &mut self.orientation,
                        Orientation::Portrait,
                        tr("Portrait"),
                    );
                    ui.selectable_value(
                        &mut self.orientation,
                        Orientation::Landscape,
                        tr("Landscape"),
                    );
                });
                ui.end_row();

                ui.label(tr("Scaling"));
                ComboBox::from_id_salt("pdf-print-scaling")
                    .selected_text(size_name(self.size))
                    .show_ui(ui, |ui| {
                        for mode in [SizeMode::Shrink, SizeMode::Fit, SizeMode::Actual] {
                            ui.selectable_value(&mut self.size, mode, size_name(mode));
                        }
                    });
                ui.end_row();

                if self.printer.is_some() {
                    let label = ui.label(tr("Copies"));
                    ui.add(egui::DragValue::new(&mut self.copies).range(1..=999))
                        .labelled_by(label.id);
                    ui.end_row();
                }
            });
    }

    fn start_job(&mut self, ctx: &Context) {
        let pages = match self.pages {
            PageChoice::All => Pages::All,
            PageChoice::Current => Pages::Current(self.current),
            PageChoice::Range => Pages::Range(self.range.clone()),
        };
        if let Err(e) = pages.select(self.count) {
            self.error = Some(e.to_string());
            return;
        }
        self.error = None;
        let destination = match self.printer.and_then(|idx| self.printers.get(idx)) {
            Some(printer) => Destination::Printer {
                name: printer.name.clone(),
                copies: self.copies,
            },
            None => {
                let Some(path) = crate::dialog_owner::file_dialog()
                    .set_title(tr("Save as PDF"))
                    .set_file_name(&self.suggested_name)
                    .add_filter("PDF", &["pdf"])
                    .save_file()
                else {
                    return;
                };
                Destination::Pdf(path)
            }
        };
        let options = Options {
            pages,
            paper: self.paper,
            orientation: self.orientation,
            size: self.size,
        };
        let (source, password, title, layers) = (
            self.source.clone(),
            self.password.clone(),
            self.title.clone(),
            self.layers.clone(),
        );
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        match std::thread::Builder::new()
            .name("pdf-print".into())
            .spawn(move || {
                let result = print::print(
                    &source,
                    password.as_deref(),
                    &title,
                    layers.as_deref(),
                    &options,
                    destination,
                );
                let _ = tx.send(result);
                wake.request_repaint();
            }) {
            Ok(_) => self.job = Some(rx),
            Err(e) => self.error = Some(trf("Can't print: {error}", &[("error", &e)])),
        }
    }
}

fn size_name(mode: SizeMode) -> &'static str {
    match mode {
        SizeMode::Shrink => tr("Shrink Oversized Pages"),
        SizeMode::Actual | SizeMode::Custom(_) => tr("Actual Size"),
        SizeMode::Fit => tr("Fit to Page"),
    }
}

fn printer_name(printer: &Printer) -> &str {
    if printer.description.is_empty() {
        &printer.name
    } else {
        &printer.description
    }
}

enum Action {
    KeepOpen,
    Cancel,
    Done,
}

pub(super) fn show(
    doc: &mut Open,
    ctx: &Context,
    lib: &falcon_library::Library,
    item: &falcon_library::model::Item,
) -> Option<&'static str> {
    if std::mem::take(&mut doc.print) && doc.print_dialog.is_none() {
        doc.print_dialog = Some(Dialog::open(
            ctx,
            doc,
            item.original_path(lib.root()),
            &item.name,
        ));
    }
    let dialog = doc.print_dialog.as_mut()?;
    match dialog.draw(ctx) {
        Action::KeepOpen => None,
        Action::Cancel => {
            doc.print_dialog = None;
            None
        }
        Action::Done => {
            let message = if dialog.printer.is_some() {
                tr("Print Job Sent")
            } else {
                tr("Print PDF Saved")
            };
            doc.print_dialog = None;
            Some(message)
        }
    }
}
