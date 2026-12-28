//! Co-pilot: the workbench with an agent in the place of the market. What the agent does is played on a draft, one step at a time;
//! the user looks at the versions and decides.
use super::{dock::changed, history::change_lines, *};
use crate::{compare::{metric, Metric, METRICS}, copilot::{self, Marks, Session, ORIGINAL}, diff, levels::{self, Text}};
use gpui_kit::component::{input::Input, scroll::ScrollableElement};
use serde_json::json;
use std::{cell::{Cell, RefCell}, time::{Instant, SystemTime}};

/// How a session ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Done {
    Kept(String),
    Original,
    /// All versions became variants of the fit.
    Saved,
    /// The user goes on alone from this version.
    Taken(String),
}

/// Where the agent's cursor is and where it is going.
#[derive(Default)]
struct Cursor {
    from: Cell<Point<Pixels>>,
    to: Cell<Option<Point<Pixels>>>,
    since: Cell<Option<Instant>>,
    /// The row it works on and the list around it, as they were last drawn.
    row: Cell<Option<Bounds<Pixels>>>,
    around: Cell<Bounds<Pixels>>,
}
const GLIDE: f32 = 0.4;

#[derive(Default)]
pub struct Pilot {
    pub session: Option<Rc<Session>>,
    pub results: Option<copilot::Results>,
    /// Steps done so far, and the one being done.
    pub played: usize,
    pub acting: Option<usize>,
    /// The version on screen, by key.
    pub showing: String,
    /// Follows the agent from version to version until the user picks one.
    follow: bool,
    pub done: Option<Done>,
    /// Something is here that the user has not looked at yet.
    pub(super) new: bool,
    problem: Option<String>,
    pub messages: Vec<String>,
    time: Option<SystemTime>,
    call: String,
    cursor: Rc<Cursor>,
    written: RefCell<(String, String)>,
}

impl Pilot {
    /// The session, while there is still something to decide.
    pub(super) fn open(&self) -> Option<&Rc<Session>> {
        self.session.as_ref().filter(|_| self.done.is_none())
    }
    pub(super) fn result(&self) -> Option<&Result<Value, String>> {
        self.session.as_ref()?.result(self.results.as_ref()?, &self.showing, self.played)
    }
    pub(super) fn original(&self) -> Option<&Value> {
        self.results.as_ref()?.first()?.as_ref().ok()
    }
}

fn key_metrics() -> impl Iterator<Item = &'static Metric> {
    ["dps", "ehp", "speed", "price"].into_iter().filter_map(metric)
}

impl Main {
    /// Looks whether an agent has something to do here, and tells it what the user is doing.
    pub(super) fn look_for_steps(&mut self, cx: &mut Context<Self>) {
        self.write_state();
        let time = copilot::written(self.store.path());
        if time == self.pilot.time {
            return;
        }
        let first = self.pilot.time.is_none() && self.pilot.session.is_none();
        self.pilot.time = time;
        let Some(time) = time else { return };
        let Ok(text) = std::fs::read_to_string(copilot::file(self.store.path())) else { return };
        self.pilot.call = serde_json::from_str::<Value>(&text).ok().and_then(|value| value["id"].as_str().map(str::to_owned)).unwrap_or_default();
        let session = match copilot::read(&text, &self.store.library, self.pilot.session.as_deref()) {
            Ok(session) => session,
            Err(problem) => {
                self.pilot.problem = Some(problem);
                self.write_state();
                return cx.notify();
            }
        };
        self.pilot.problem = None;
        let same = self.pilot.session.as_ref().is_some_and(|own| own.id == session.id);
        if !same {
            self.pilot.played = 0;
            self.pilot.showing = ORIGINAL.to_owned();
            self.pilot.messages.clear();
            self.pilot.done = None;
        }
        self.pilot.follow = true;
        self.pilot.results = None;
        let session = Rc::new(session);
        let requests = session.requests(&self.store.library);
        self.pilot.session = Some(session.clone());
        self.copilot_calculation = cx.spawn(async move |this, cx| {
            let results = cx.background_executor().spawn(async move { requests.into_iter().map(|request| request.and_then(|request| stats::run(&request))).collect() }).await;
            let _ = this.update(cx, |this, cx| {
                this.pilot.results = Some(results);
                this.write_state();
                cx.notify();
            });
        });
        // Steps from long ago are not played again when the app starts.
        if first && time.elapsed().is_ok_and(|age| age > Duration::from_secs(120)) {
            self.pilot.played = session.steps.len();
            self.pilot.showing = session.steps.last().map(|step| step.option.clone()).unwrap_or_default();
            return cx.notify();
        }
        if self.mode != Mode::Copilot {
            let working = self.window.update(cx, |_, window, _| window.is_window_active()).unwrap_or(false);
            if working {
                self.pilot.new = true;
                self.tell(tf!("{} is working on {}: click Co-pilot at the top left to watch", "{} 正在改 {}，点左上角“协作”看", session.agent, session.base.name), false, cx);
            } else {
                self.switch(Mode::Copilot, cx);
            }
        } else if !same {
            self.open_session_fit(cx);
        }
        self.play(cx);
    }

    /// Brings the fit the agent works on into the middle.
    pub(super) fn open_session_fit(&mut self, cx: &mut Context<Self>) {
        self.place = None;
        let Some(key) = self.pilot.session.as_ref().map(|session| session.key()).filter(|key| self.key().as_ref() != Some(key) && self.store.library.fits.contains_key(&key.fit)) else { return };
        let (window, this) = (self.window, cx.entity());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| this.update(cx, |this, cx| this.open(key, window, cx)));
        });
    }

    /// Plays the steps that have not been shown: first where, then what. Faster when there are many.
    fn play(&mut self, cx: &mut Context<Self>) {
        self.play_timer = cx.spawn(async move |this, cx| loop {
            let next = this.update(cx, |this, cx| {
                cx.notify();
                let steps = this.pilot.session.as_ref().map_or(0, |session| session.steps.len());
                let Some(session) = this.pilot.session.clone().filter(|_| this.pilot.played < steps) else {
                    this.pilot.acting = None;
                    if let Some(best) = this.pilot.session.as_ref().and_then(|session| session.ask.as_ref()?.best.clone()).filter(|_| this.pilot.follow) {
                        this.pilot.showing = best;
                    }
                    return None;
                };
                let step = this.pilot.played;
                this.pilot.acting = Some(step);
                if this.pilot.follow {
                    this.pilot.showing = session.steps[step].option.clone();
                }
                Some(if steps - step > 8 { 0.35 } else { 1.0 })
            });
            let Ok(Some(pace)) = next else { return };
            cx.background_executor().timer(Duration::from_secs_f32(0.8 * pace)).await;
            if this.update(cx, |this, cx| { this.pilot.played += 1; cx.notify(); }).is_err() {
                return;
            }
            cx.background_executor().timer(Duration::from_secs_f32(1.0 * pace)).await;
        });
    }

    /// What the user has open and how the agent's steps went, for the agent. Written only when it is not what it was.
    pub(super) fn write_state(&self) {
        let library = &self.store.library;
        let newest = library.fits.values().filter_map(|fit| fit.modified.as_ref()).max();
        let (pilot, open) = (&self.pilot, self.document());
        let key = format!("{:?} {:?} {:?} {:?} {newest:?} {} {} {} {} {:?} {} {} {} {:?} {:?}", self.mode, self.key(), self.place, self.picked, library.fits.len(), self.store.changes(), lang::now().code(),
            pilot.call, pilot.results.is_some(), pilot.showing, pilot.messages.len(), pilot.acting.is_some(), pilot.done, pilot.problem);
        if pilot.written.borrow().0 == key {
            return;
        }
        let place = |place: &exfa_format::Place| json!({ "folder": place.folder, "name": place.name, "notes": levels::word(place.info.as_ref().and_then(|info| info.notes.as_deref()), &place.info.as_ref().and_then(|info| info.i18n.clone()), "notes") });
        let collections: Vec<_> = exfa_format::list_collections(library).collections.iter().map(|own| {
            let mut answer = place(&own.place);
            answer["sets"] = own.sets.iter().map(place).collect();
            answer
        }).collect();
        let variants = |fit: &exfa_format::FitDocument| fit.variants.iter().map(|own| json!({ "id": own.id, "name": levels::part_name(fit, Some(&own.id)) })).collect::<Vec<_>>();
        let mut fits: Vec<_> = library.fits.values().collect();
        fits.sort_by(|left, right| right.modified.cmp(&left.modified));
        let fits: Vec<_> = fits.iter().take(300).map(|fit| json!({
            "id": fit.id, "name": levels::fit_name(fit), "ship": catalog::english_name(fit.fit.ship.type_id), "folder": fit.folder, "variants": variants(fit),
        })).collect();
        let picked = open.as_ref().zip(self.picked).and_then(|(open, picked)| model::item_at(&open.fit, picked)).map(|item| json!({ "type_id": item, "name": catalog::english_name(item) }));
        let session = pilot.session.as_ref().map(|session| {
            let mut answer = match &pilot.results { Some(results) => session.answer(results), None => json!({ "session": session.id }) };
            answer["showing"] = json!(pilot.showing);
            answer["playing"] = json!(pilot.acting.is_some());
            answer["messages"] = json!(pilot.messages);
            answer["done"] = match &pilot.done {
                None => Value::Null,
                Some(Done::Kept(option)) => json!({ "what": "kept", "option": option }),
                Some(Done::Original) => json!({ "what": "original" }),
                Some(Done::Saved) => json!({ "what": "saved" }),
                Some(Done::Taken(option)) => json!({ "what": "taken", "option": option }),
            };
            answer
        });
        let state = json!({
            "format": "exfa/desktop@1", "pid": std::process::id(), "language": lang::now().code(),
            "mode": match self.mode { Mode::Workbench => "workbench", Mode::Copilot => "copilot", Mode::Show => "show" },
            "fit": open.zip(self.key()).map(|(open, key)| json!({
                "id": open.id, "name": levels::fit_name(&open), "ship": catalog::english_name(open.fit.ship.type_id), "folder": open.folder,
                "notes": levels::fit_text(&open, Text::Notes), "warning": levels::fit_text(&open, Text::Warning),
                "variant": key.variant, "variant_name": levels::part_name(&open, key.variant.as_deref()), "variant_notes": levels::part_text(&open, key.variant.as_deref(), Text::Notes),
                "variants": variants(&open), "eft": model::eft_text(library, &key).ok(), "selected": picked,
            })),
            "folder_open": self.place, "fits": fits, "collections": collections, "copilot": session, "problem": pilot.problem.as_ref().map(|problem| json!({ "call": pilot.call, "text": problem })),
        }).to_string();
        if pilot.written.borrow().1 == state || copilot::write(&copilot::state_file(self.store.path()), &state).is_ok() {
            *pilot.written.borrow_mut() = (key, state);
        }
    }

    pub fn show_version(&mut self, key: &str, cx: &mut Context<Self>) {
        self.pilot.showing = key.to_owned();
        self.pilot.follow = false;
        cx.notify();
    }

    /// The user's decision. The agent's file goes away; its work is in the fit, in new variants of it, or gone.
    pub fn finish(&mut self, done: Done, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.pilot.open().cloned() else { return };
        self.take_names(cx);
        let known = self.store.library.fits.contains_key(&session.base.id);
        let steps = session.steps.len();
        let open = session.key();
        let notice = match &done {
            Done::Original => t("Nothing was changed", "什么都没有改").to_owned(),
            Done::Kept(option) | Done::Taken(option) => {
                let fit = session.fit(option, steps).clone();
                if known { self.store.take_over(&open, fit, Some(&session.agent), &session.name(option)) } else { self.store.put_fit(session.document(&fit)) }
                tf!("The fit is now “{}”. The one before is in its history", "配置现在是“{}”，之前那一版在历史里", session.name(option))
            }
            Done::Saved => {
                let versions = session.options.iter().map(|option| (option.name.clone(), session.fit(&option.key, steps).clone())).collect();
                self.store.together(|store| {
                    if !known { store.put_fit(session.base.clone()) }
                    store.add_variants(&open, versions);
                });
                t("All of them are variants of this fit now, the original is unchanged", "几套都存成这个配置的变体了，原来那套没有动").to_owned()
            }
        };
        self.play_timer = Task::ready(());
        self.pilot.played = steps;
        self.pilot.acting = None;
        self.pilot.done = Some(done.clone());
        let _ = std::fs::remove_file(copilot::file(self.store.path()));
        self.pilot.time = None;
        if self.store.library.fits.contains_key(&open.fit) {
            self.open(open, window, cx);
        }
        if done == Done::Saved {
            self.library_open = Some(true);
        }
        if matches!(done, Done::Taken(_)) {
            self.switch(Mode::Workbench, cx);
        }
        self.tell(notice, false, cx);
        self.changed(cx);
        self.write_state();
    }

    pub(super) fn send_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.say.read(cx).value().trim().to_owned();
        if text.is_empty() || self.pilot.open().is_none() {
            return;
        }
        self.pilot.messages.push(text);
        self.say.update(cx, |input, cx| input.set_value("", window, cx));
        self.write_state();
        cx.notify();
    }

    /// The left column of this mode: what the agent is after, what it did, and the user's choice.
    pub(super) fn agent_column(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(session) = self.pilot.session.clone() else { return self.agent_idle(cx).into_any_element() };
        let pilot = &self.pilot;
        let open = pilot.open().is_some();
        let status = match (&pilot.done, pilot.acting, &session.ask) {
            (Some(Done::Kept(option)), ..) => tf!("you kept “{}”", "你用了“{}”", session.name(option)),
            (Some(Done::Original), ..) => t("you kept the original", "你留了原来的").to_owned(),
            (Some(Done::Saved), ..) => t("saved as variants", "都存成变体了").to_owned(),
            (Some(Done::Taken(_)), ..) => t("you took over", "你接手了").to_owned(),
            (None, Some(_), _) => t("working…", "正在操作…").to_owned(),
            (None, None, Some(_)) => t("waiting for you", "等你选").to_owned(),
            (None, None, None) => t("thinking…", "在想下一步…").to_owned(),
        };
        let several = session.options.len() > 1;
        let steps = session.steps.iter().enumerate().take(pilot.played + usize::from(pilot.acting.is_some())).map(|(index, step)| {
            let acting = pilot.acting == Some(index);
            // The first step of an option is compared with where the option starts, which can be the end of another one.
            let stats = pilot.results.as_ref().and_then(|results| Some((results.get(index + 1)?.as_ref().ok()?, session.result(results, &step.option, index)?.as_ref().ok()?)));
            let deltas: Vec<_> = METRICS.iter().filter(|metric| !matches!(metric.key, "weapon_dps" | "drone_dps" | "dps_vs_target" | "cap_time" | "tank_sustained" | "problems")).filter_map(|metric| {
                let (now, old) = (metric.value(stats?.0, None)?, metric.value(stats?.1, None)?);
                let better = metric.beats(now, old)?;
                Some((((now - old) / old.abs().max(1e-6)).abs(), metric, now - old, better))
            }).collect();
            let mut deltas = deltas;
            deltas.sort_by(|left, right| right.0.total_cmp(&left.0));
            h_flex().id(("step", index)).w_full().items_start().gap(px(8.)).px(px(10.)).py(px(7.)).border_l_2().border_color(if acting { colors::info() } else { transparent_black() })
                .when(acting, |view| view.bg(colors::info().opacity(0.12)))
                .child(div().size(px(17.)).flex_none().rounded_full().flex().items_center().justify_center().text_size(px(10.)).font_weight(FontWeight::BOLD)
                    .bg(if acting { colors::info() } else { colors::panel2() }).text_color(if acting { colors::bg() } else { colors::muted() }).child((index + 1).to_string()))
                .child(v_flex().flex_1().min_w_0().gap(px(3.))
                    .when(several, |view| view.child(div().text_size(px(10.)).text_color(colors::info()).child(session.name(&step.option))))
                    .when(!step.text.is_empty(), |view| view.child(step.text.clone()))
                    .child(change_lines(&step.changes, cx))
                    .children(step.problems.iter().map(|problem| div().text_color(colors::bad()).child(problem.clone())))
                    .when(index < pilot.played && !deltas.is_empty(), |view| view.child(h_flex().w_full().flex_wrap().gap(px(4.)).children(deltas.into_iter().take(4).map(|(_, metric, delta, better)| {
                        let color = if better { colors::ok() } else { colors::bad() };
                        div().px(px(5.)).rounded(px(3.)).bg(color.opacity(0.13)).text_color(color).text_size(px(10.)).whitespace_nowrap()
                            .child(format!("{} {}{} {}", metric.label(), if delta > 0.0 { "+" } else { "−" }, metric.text(delta.abs()), metric.unit()).trim_end().to_owned())
                    })))))
        }).collect::<Vec<_>>();
        let said = pilot.messages.iter().map(|text| h_flex().w_full().justify_end().px(px(10.)).py(px(4.)).child(div().max_w(px(230.)).px(px(8.)).py(px(4.)).rounded(px(6.)).bg(colors::selected()).child(text.clone()))).collect::<Vec<_>>();
        v_flex().size_full()
            .child(h_flex().w_full().h(px(25.)).flex_none().px(px(10.)).gap(px(6.)).border_b_1().border_color(colors::line())
                .child(div().size(px(8.)).rounded_full().bg(if open { colors::info() } else { colors::dim() }))
                .child(div().font_weight(FontWeight::BOLD).text_color(colors::info()).child(session.agent.clone())).child(muted(status)))
            .when(!session.goal.is_empty(), |view| view.child(div().w_full().flex_none().px(px(10.)).py(px(8.)).border_b_1().border_color(colors::line()).text_size(px(13.)).line_height(px(18.)).child(session.goal.clone())))
            .child(div().id("steps").flex_1().min_h_0().w_full().overflow_y_scrollbar().child(v_flex().w_full().children(steps).children(said)
                .children(pilot.problem.clone().map(|problem| div().px(px(10.)).py(px(6.)).text_color(colors::bad()).child(problem)))))
            .when(open && pilot.played > 0 && pilot.played >= session.steps.len() && pilot.acting.is_none(), |view| view.child(self.choices(&session, cx)))
            .when(open, |view| view.child(h_flex().w_full().flex_none().gap(px(5.)).p(px(8.)).border_t_1().border_color(colors::line())
                .child(div().flex_1().min_w_0().child(Input::new(&self.say).xsmall())).child(mini("say-it", t("Send", "发送")).on_click(cx.listener(|this, _, window, cx| this.send_message(window, cx))))))
            .into_any_element()
    }

    /// The versions with their numbers, and what can be done with them.
    fn choices(&self, session: &Rc<Session>, cx: &mut Context<Self>) -> impl IntoElement {
        let pilot = &self.pilot;
        let ask = session.ask.as_ref();
        let original = pilot.original();
        let keys = std::iter::once(ORIGINAL.to_owned()).chain(session.options.iter().filter(|option| option.key != ORIGINAL && session.steps.iter().take(pilot.played).any(|step| step.option == option.key)).map(|option| option.key.clone()));
        let cards = keys.enumerate().map(|(index, key)| {
            let on = pilot.showing == key;
            let result = pilot.results.as_ref().and_then(|results| session.result(results, &key, pilot.played)?.as_ref().ok());
            let text = session.options.iter().find(|option| option.key == key).map(|option| option.text.clone()).unwrap_or_default();
            let best = ask.is_some_and(|ask| ask.best.as_ref() == Some(&key));
            let own = key.clone();
            clickable(("version-card", index), session.name(&key)).w_full().flex().flex_col().gap(px(2.)).px(px(8.)).py(px(5.)).rounded(px(3.)).border_1()
                .border_color(if on { colors::info() } else { colors::line() }).when(on, |view| view.bg(colors::info().opacity(0.12))).hover(|style| style.border_color(colors::info()))
                .child(h_flex().w_full().gap(px(6.)).child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(session.name(&key)))
                    .when(best, |view| view.child(div().flex_none().text_color(colors::accent2()).child(t("★ Recommended", "★ 推荐")))))
                .when(!text.is_empty(), |view| view.child(muted(text)))
                .child(h_flex().w_full().flex_wrap().gap_x(px(10.)).text_size(px(11.)).children(key_metrics().map(|metric| h_flex().gap(px(4.)).child(muted(metric.label()))
                    .child(changed(metric, result.and_then(|result| metric.value(result, None)), original.and_then(|original| metric.value(original, None)))))))
                .on_click(cx.listener(move |this, _, _, cx| this.show_version(&own, cx)))
        }).collect::<Vec<_>>();
        let showing = pilot.showing.clone();
        let is_original = showing == ORIGINAL && !session.options.iter().any(|option| option.key == ORIGINAL);
        let taken = showing.clone();
        v_flex().w_full().flex_none().max_h(px(380.)).gap(px(5.)).p(px(8.)).border_t_1().border_color(colors::line()).bg(colors::panel2())
            .children(ask.filter(|ask| !ask.text.is_empty()).map(|ask| div().pb(px(2.)).text_size(px(13.)).line_height(px(18.)).child(ask.text.clone())))
            .child(div().id("versions-list").w_full().min_h_0().overflow_y_scrollbar().child(v_flex().w_full().gap(px(5.)).children(cards)))
            .child(h_flex().w_full().flex_none().flex_wrap().gap(px(5.)).pt(px(3.))
                .child(clickable("keep", t("Keep this one", "就用这套")).px(px(10.)).h(px(22.)).flex().items_center().rounded(px(3.)).bg(colors::accent()).text_color(colors::bg()).font_weight(FontWeight::BOLD).hover(|style| style.bg(colors::accent2()))
                    .child(if is_original { t("Keep the original", "不改了，留原来的") } else { t("Keep this one", "就用这套") })
                    .on_click(cx.listener(move |this, _, window, cx| this.finish(if is_original { Done::Original } else { Done::Kept(showing.clone()) }, window, cx))))
                .child(mini("save-versions", if session.options.len() > 1 { t("Save all as variants", "都存成变体") } else { t("Save as a variant", "另存成变体") }).h(px(22.)).on_click(cx.listener(|this, _, window, cx| this.finish(Done::Saved, window, cx))))
                .when(!is_original, |view| view.child(mini("take-over", t("Take over", "我来接着改")).h(px(22.)).on_click(cx.listener(move |this, _, window, cx| this.finish(Done::Taken(taken.clone()), window, cx))))))
    }

    fn agent_idle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.fit_name().unwrap_or_else(|| t("my Vexor", "我的狂怒者").to_owned());
        let asks = [tf!("In EXFA, make “{name}” tankier without losing its range", "在 EXFA 里把“{name}”改硬一点，射程别丢"), tf!("Give me two cheaper versions of “{name}” to choose from", "给我两套更便宜的“{name}”，我来选"),
            tf!("“{name}” is not cap stable. Fix it and show me what it costs", "“{name}”电容不稳，改好它，让我看看代价")];
        v_flex().size_full().p(px(12.)).gap(px(10.)).line_height(px(18.)).text_size(px(13.))
            .child(h_flex().gap(px(6.)).child(div().size(px(8.)).rounded_full().bg(colors::dim())).child(div().font_weight(FontWeight::BOLD).child(t("No agent at work", "现在没有 agent 在操作"))))
            .child(muted(t("Ask Claude in your chat to work on this fit. You will see every step here as it happens, and your fit stays as it is until you say “Keep this one”.", "在和 Claude 的对话里让它改这个配置。它每一步都会在这里演示出来；你点“就用这套”之前，原来的配置不会动。")))
            .child(muted(t("For example (click to copy):", "比如（点一下复制）：")))
            .children(asks.into_iter().enumerate().map(|(index, text)| clickable(("example", index), text.clone()).w_full().px(px(8.)).py(px(6.)).rounded(px(3.)).border_1().border_color(colors::line2()).hover(|style| style.border_color(colors::info())).child(text.clone())
                .on_click(cx.listener(move |this, _, _, cx| { cx.write_to_clipboard(ClipboardItem::new_string(text.clone())); this.tell(t("Copied. Paste it into your chat", "已复制，粘贴到对话里"), false, cx); }))))
            .child(div().flex_1())
            .children(self.pilot.problem.clone().map(|problem| div().text_color(colors::bad()).child(problem)))
            .child(muted(tf!("The EXFA MCP server finds this window when EXFA_LIBRARY is {}", "EXFA 的 MCP 服务要把 EXFA_LIBRARY 设成 {}，才找得到这个窗口", self.store.path().display())).text_size(px(11.)).line_height(px(15.)))
    }

    /// The draft in the place of the fit: one tab per version, changed rows marked, the agent's cursor on the row it works on.
    pub(super) fn draft_view(&self, session: &Rc<Session>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let pilot = &self.pilot;
        let fit = session.fit(&pilot.showing, pilot.played);
        let document = session.document(fit);
        let acting = pilot.acting.and_then(|step| session.steps.get(step)).filter(|step| step.option == pilot.showing);
        let marks = Marks::new(&session.base.fit, acting.map_or(&[], |step| &step.touched));
        let ship = fit.ship.type_id;
        let versions = std::iter::once(ORIGINAL.to_owned()).chain(session.options.iter().map(|option| option.key.clone()).filter(|key| key != ORIGINAL)).enumerate().map(|(index, key)| {
            let on = pilot.showing == key;
            tab(("version-tab", index), session.name(&key), on).when(on, |view| view.border_color(colors::info()).text_color(colors::info())).on_click(cx.listener(move |this, _, _, cx| this.show_version(&key, cx)))
        }).collect::<Vec<_>>();
        let count = diff::changes(&session.base.fit, fit).len();
        v_flex().size_full()
            .child(h_flex().w_full().flex_none().gap(px(6.)).p(px(5.)).bg(colors::panel()).border_b_1().border_color(colors::line())
                .child(picture(ship, 32., cx))
                .child(v_flex().flex_1().min_w_0().line_height(px(16.)).child(div().truncate().text_size(px(14.)).font_weight(FontWeight::BOLD).child(session.base.name.clone()))
                    .child(div().truncate().text_size(px(10.)).text_color(colors::muted()).child(catalog::name(ship))))
                .child(div().flex_none().px(px(8.)).py(px(3.)).rounded(px(3.)).bg(colors::info().opacity(0.15)).text_color(colors::info()).whitespace_nowrap()
                    .child(match count { 0 => t("Draft: no changes yet", "草稿：还没有改动").to_owned(), 1 => t("Draft: 1 change, your fit is untouched", "草稿：1 处改动，你的配置还没动").to_owned(), _ => tf!("Draft: {count} changes, your fit is untouched", "草稿：{count} 处改动，你的配置还没动") })))
            .child(h_flex().w_full().flex_none().bg(colors::panel()).border_b_1().border_color(colors::line()).children(versions))
            .child(div().relative().flex_1().min_h_0().w_full().flex().flex_col().child(self.fitted(&document, pilot.result().and_then(|result| result.as_ref().ok()), Some(&marks), window, cx)).children(self.cursor(session, window)))
            .into_any_element()
    }

    /// Lets the row the agent works on say where it is, and scrolls to it.
    pub(super) fn row_probe(&self) -> impl IntoElement + use<> {
        let (cursor, scroll) = (self.pilot.cursor.clone(), self.fitted_scroll.clone());
        canvas(move |bounds, window, _| {
            if cursor.row.replace(Some(bounds)) != Some(bounds) {
                let list = scroll.bounds();
                let (above, below) = (list.top() - bounds.top(), bounds.bottom() - list.bottom());
                if above > px(0.) || below > px(0.) {
                    let offset = scroll.offset();
                    scroll.set_offset(point(offset.x, (offset.y + if above > px(0.) { above + px(60.) } else { -below - px(60.) }).min(px(0.))));
                }
                window.request_animation_frame();
            }
        }, |_, _, _, _| {}).absolute().inset_0()
    }

    fn cursor(&self, session: &Session, window: &Window) -> Vec<AnyElement> {
        let cursor = self.pilot.cursor.clone();
        let around = {
            let cursor = cursor.clone();
            canvas(move |bounds, _, _| cursor.around.set(bounds), |_, _, _, _| {}).absolute().inset_0().into_any_element()
        };
        if self.pilot.acting.is_none() {
            cursor.row.set(None);
            return vec![around];
        }
        let origin = cursor.around.get();
        let target = cursor.row.get().map(|row| point((row.left() - origin.left() + px(150.)).min(origin.size.width - px(110.)), row.top() - origin.top() + px(9.)));
        let progress = || cursor.since.get().map_or(1.0, |since| (since.elapsed().as_secs_f32() / GLIDE).min(1.0));
        let now = |progress: f32| cursor.to.get().map(|to| {
            let (from, eased) = (cursor.from.get(), 1.0 - (1.0 - progress).powi(3));
            point(from.x + (to.x - from.x) * eased, from.y + (to.y - from.y) * eased)
        });
        if let Some(target) = target.filter(|target| cursor.to.get() != Some(*target)) {
            // It comes in from the agent's column the first time.
            cursor.from.set(now(progress()).unwrap_or(point(px(-20.), origin.size.height / 2.)));
            cursor.to.set(Some(target));
            cursor.since.set(Some(Instant::now()));
        }
        let at = progress();
        if at < 1.0 {
            window.request_animation_frame();
        }
        let Some(place) = now(at) else { return vec![around] };
        let arrow = canvas(|_, _, _| {}, |bounds, _, window, _| {
            let corner = |x: f32, y: f32| point(bounds.left() + px(x), bounds.top() + px(y));
            for (grow, color) in [(1.6, colors::bg()), (0.0, colors::info())] {
                let mut path = PathBuilder::fill();
                path.move_to(corner(-grow, -grow * 2.0));
                for (x, y) in [(-grow, 17.0 + grow * 2.0), (4.3, 13.0 + grow), (12.0 + grow * 2.0, 12.6 + grow)] {
                    path.line_to(corner(x, y));
                }
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        }).size(px(16.));
        vec![around, div().absolute().left(place.x).top(place.y).child(arrow)
            .child(div().absolute().left(px(12.)).top(px(14.)).px(px(7.)).py(px(1.)).rounded(px(9.)).bg(colors::info()).text_color(colors::bg()).font_weight(FontWeight::BOLD).text_size(px(11.)).whitespace_nowrap().child(session.agent.clone())).into_any_element()]
    }

    /// The main numbers of the version on screen against the original.
    pub(super) fn deltas_view(&self) -> Option<Div> {
        let (now, original) = (self.pilot.result()?.as_ref().ok()?, self.pilot.original()?);
        let rows: Vec<_> = METRICS.iter().filter(|metric| !matches!(metric.key, "weapon_dps" | "drone_dps" | "dps_vs_target" | "cap_time" | "tank" | "lock_range" | "scan_res")).filter_map(|metric| {
            let (value, base) = (metric.value(now, None), metric.value(original, None));
            (value.unwrap_or(0.0) != 0.0 || base.unwrap_or(0.0) != 0.0).then(|| {
                let moved = value.zip(base).is_some_and(|(value, base)| metric.beats(value, base).is_some());
                h_flex().w_full().justify_between().px(px(4.)).rounded(px(2.)).when(moved, |view| view.bg(colors::info().opacity(0.10))).child(muted(metric.label())).child(changed(metric, value, base))
            })
        }).collect();
        Some(section(t("Against the original", "和原来相比"), None).children(rows))
    }
}
