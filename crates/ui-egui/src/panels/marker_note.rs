//! The quick marker comment for review passes, on with Markers ▸ Comment on Add Marker (`markers.reviewComments`; the
//! Markers panel's Add Marker button uses it always). Add Marker (M) from a key, a button or a menu opens a one-line Comment
//! field at the playhead; Enter places the marker with the comment, Escape places nothing. A click on a marker (on the
//! Timeline ruler or a monitor's scrub bar) opens the same field on that marker's comment, and Enter saves it. Edit
//! Marker… in the field's footer opens the full Edit Marker dialog. Scripts and agents (`engine.execute`) are not
//! routed here: their `markers.add` always adds.
use craft::ui::contract::Bind;
use craft::ui::patterns::form_dialogs::{DialogFields, HostedParamDialog, Param, ParamDialog, ParamKind, ParamResult};
use craft::ui::sections::{DialogRole, FooterButton};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use super::command_forms::{self, Accepted, ActionDone, FormOwner};
use super::marker_properties::Owner;
use crate::FilmcraftApp;

/// The dialog key, also the automation key of its fields (`markerNote.comment`, `markerNote.ok`).
pub const KEY: &str = "markerNote";

/// What the app keeps between passes for the quick comment.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// A marker pressed on a ruler, with its place at the press: it opens once the button is up and the marker did not
    /// move (a drag moves it and opens nothing).
    pub pressed: Option<(Owner, u64, Tick, Tick)>,
    /// Edit Marker… was clicked in the field's footer: the full dialog opens on the next pass.
    pub details: Option<(Owner, u64)>,
}

struct Note {
    owner: Owner,
    /// The marker whose comment is edited; `None` adds a marker at `time` on Enter.
    marker: Option<u64>,
    time: Tick,
    /// The color of an Add Colored Marker command.
    color: Option<Value>,
}

impl FormOwner for Note {
    fn accept(&mut self, app: &mut FilmcraftApp, _: &egui::Context, result: &ParamResult) -> Accepted {
        let comment = result.fields.text("comment").unwrap_or_default().trim().to_owned();
        let mut p = self.owner.params();
        let command = match self.marker {
            None => {
                p["time"] = json!(self.time.0);
                p["comment"] = json!(comment);
                if let Some(color) = &self.color {
                    p["color"] = color.clone();
                }
                "markers.add"
            }
            Some(id) => {
                let unchanged = self
                    .owner
                    .details(app)
                    .and_then(|d| d.3.into_iter().find(|m| m.id.0 == id))
                    .is_some_and(|m| m.comment == comment);
                if unchanged {
                    return Accepted::Close;
                }
                p["marker"] = json!(id);
                p["comment"] = json!(comment);
                "markers.edit"
            }
        };
        match app.session.execute(command, p) {
            Ok(_) => Accepted::Close,
            Err(error) => Accepted::Refused(error.to_string()),
        }
    }

    fn action(&mut self, app: &mut FilmcraftApp, form: &mut HostedParamDialog, id: &str) -> ActionDone {
        let Some(marker) = self.marker else { return ActionDone::Stay };
        match id {
            "details" => {
                app.ui.marker_note.details = Some((self.owner, marker));
                ActionDone::Close
            }
            "delete" => {
                let mut p = self.owner.params();
                p["marker"] = json!(marker);
                match app.session.execute("markers.delete", p) {
                    Ok(_) => ActionDone::Close,
                    Err(error) => {
                        form.refuse(Some(error.to_string().into()));
                        ActionDone::Stay
                    }
                }
            }
            _ => ActionDone::Stay,
        }
    }
}

/// Opens the comment field: on `marker` when given, otherwise for a new marker of `owner` at `time`.
fn open(app: &mut FilmcraftApp, ctx: &egui::Context, owner: Owner, marker: Option<&filmcraft_project::Marker>, time: Tick, color: Option<Value>) {
    // Review stops on the frame the comment is about; the playhead stays where it is.
    app.stop_for_scrub();
    let existing = marker.is_some();
    let mut fields = DialogFields::new();
    fields.set("comment", marker.map(|m| m.comment.clone()).unwrap_or_default());
    let form = HostedParamDialog::new(ctx, KEY, fields, move |fields| {
        let title = if existing { tl!("Edit Marker") } else { tl!("Add Marker") };
        let mut dialog = ParamDialog::new(KEY, title, vec![Param::new("comment", tl!("Comment"), ParamKind::text(""))])
            .values(Bind::bound(fields))
            .opens_on_field(true)
            .accent_ok(true);
        if existing {
            dialog = dialog
                .extra_buttons(vec![
                    ("details".to_owned(), FooterButton::new(tl!("Edit Marker…"), DialogRole::Other).stays_open(true).start_place(0)),
                    ("delete".to_owned(), FooterButton::new(tl!("Delete"), DialogRole::Other).stays_open(true).start_place(1)),
                ])
                .button_places(3, 2);
        }
        dialog
    });
    let note = Note { owner, marker: marker.map(|m| m.id.0), time, color };
    if let Err(error) = command_forms::open(app, ctx, form, Box::new(note)) {
        app.ui.status = error;
    }
}

/// Add Marker from a key, a button or a menu (not from `engine.execute`): opens the comment field on the marker at the
/// playhead, or for a new one there. `params` are Add Marker's; a time in them adds at once, as before, and so does a
/// command with a name or comment of its own. Answers `None` when Add Marker should run as it is.
pub(crate) fn from_add_marker(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Value> {
    let has = |k: &str, is: fn(&Value) -> bool| params.get(k).is_some_and(is);
    if has("time", Value::is_i64)
        || has("frame", Value::is_i64)
        || has("seconds", Value::is_number)
        || has("timecode", Value::is_string)
        || has("name", Value::is_string)
        || has("comment", Value::is_string)
    {
        return None;
    }
    let source = params.get("target").and_then(Value::as_str) == Some("source");
    let owner = Owner::current(app, source)?;
    let (_, rate, _, markers) = owner.details(app)?;
    let playhead = if source { app.session.state.source_playhead } else { app.session.playhead() };
    // of markers already stacked there, the one drawn on top
    if let Some(marker) = markers.iter().rev().find(|m| rate.frame_at(m.start) == rate.frame_at(playhead)).cloned() {
        open(app, ctx, owner, Some(&marker), marker.start, None);
        return Some(json!({"dialog": KEY, "marker": marker.id.0}));
    }
    let color = filmcraft_engine::marker_color_commands::color_of(id).map(|c| json!(c)).or_else(|| params.get("color").filter(|c| !c.is_null()).cloned());
    // a marker added at the playhead lands on its frame (#1348)
    open(app, ctx, owner, None, rate.snap_nearest(playhead).max(Tick::ZERO), color);
    Some(json!({"dialog": KEY}))
}

/// The Markers panel's Add Marker button: the comment field at the playhead of `owner`, whatever the menu setting.
pub(crate) fn add_at_playhead(app: &mut FilmcraftApp, ctx: &egui::Context, owner: Owner) {
    let params = owner.params();
    if from_add_marker(app, ctx, "markers.add", &params).is_none() {
        app.ui.status = tl!("Marker owner is unavailable").into();
    }
}

/// A primary press on marker `id` of `owner`: its comment opens when the button comes up, unless it was dragged.
/// Only with Markers ▸ Comment on Add Marker on: otherwise a press seeks, as it always did.
pub(crate) fn pressed(app: &mut FilmcraftApp, owner: Owner, id: u64) {
    if !app.session.prefs.timeline.marker_review_comments {
        return;
    }
    let Some(marker) = owner.details(app).and_then(|d| d.3.into_iter().find(|m| m.id.0 == id)) else { return };
    app.ui.marker_note.pressed = Some((owner, id, marker.start, marker.duration));
}

/// Each pass: opens the comment of a marker clicked (pressed and let go where it was), and Edit Marker… asked for.
pub(crate) fn poll(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if let Some((owner, id)) = app.ui.marker_note.details.take()
        && let Some(marker) = owner.details(app).and_then(|d| d.3.into_iter().find(|m| m.id.0 == id))
    {
        super::marker_properties::open_owned(app, ctx, &marker, owner);
    }
    let Some((owner, id, start, duration)) = app.ui.marker_note.pressed else { return };
    if ctx.input(|i| i.pointer.primary_down()) {
        return;
    }
    app.ui.marker_note.pressed = None;
    // a double click's second press, or a click while another dialog is up, opens nothing more
    if app.ui.marker_properties.is_some() || super::dialogs::host(ctx).with(|h| !h.open_dialogs().is_empty()) {
        return;
    }
    let Some(marker) = owner.details(app).and_then(|d| d.3.into_iter().find(|m| m.id.0 == id)) else { return };
    if marker.start != start || marker.duration != duration {
        return;
    }
    open(app, ctx, owner, Some(&marker), marker.start, None);
}
