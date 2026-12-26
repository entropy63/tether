# Tether PC 0.11.0 and phone 0.8.0 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A touchpad whose rows can be moved, resized and hidden, with sensitivity, a smooth pointer, pinch to zoom and a three-finger middle click; a screen preview with a screen picker, Fit and Fill; and a notification that "Clear all" does not remove.

**Architecture:** Every rule is a small class or function without Compose or Windows in it (`PadLayout`, `landing`, `place`, `follow`, `Glide`, `Touchpad`, `SyncNotice`), tested on its own; the screens only draw what those say. Smoothing is done by the PC: the phone adds how long a move took, and the PC spreads it. Pinch is sent as Ctrl and the wheel, which PC 0.8.0 and later already know. The middle click is a new word, so the PC says in its state that it knows it.

**Tech Stack:** Rust (tether-link, tether-control), Kotlin with Jetpack Compose, Robolectric and Roborazzi tests.

**Spec:** `docs/superpowers/specs/2026-12-26-touchpad-layout-design.md` (called "touchpad spec") and `docs/superpowers/specs/2026-12-26-screen-preview-and-hide-design.md` ("preview spec"). Read both before a task.

## Global Constraints

- Work on branch `touchpad-0.8`, made from `445fc1e`. Never touch `main`, `screen-preview`, tags or other branches. Never push.
- Commit messages: one plain sentence, no attribution lines.
- The repository is public. In code, tests, docs and pictures the PC is called `My-PC`. No names, addresses or paths of the owner.
- Never read, copy, print or commit anything from the `signing` folder. Only the lead makes signed builds.
- Install nothing on the owner's phone or PC. Publish nothing.
- No new libraries.
- Without a saved choice everything looks and works as in phone 0.7.0, apart from the new buttons, pinching and the three-finger tap.
- `over` and `middle` are sent only to a PC whose state says `smooth` and `middle`: an older PC refuses the whole message.
- Limits, exactly: touch area 160 dp least and 330 dp by default; sensitivity 50 to 200 in steps of 10, 100 by default; `over` 0 to 1000; a glide lasts at most 200 ms in steps of about 8 ms and is skipped under 16 ms; zoom is decided at 12 dp and one notch (120) is 24 dp; scroll is decided at 6 dp.
- Nothing may run on the PC while nothing glides.
- Text on the screen is exactly as in the specs.
- Everything that is touched is at least 48 dp, except where today's app is smaller.
- Memory is short: never run two Gradle or cargo builds at once. Run `./gradlew --stop` after the last one.

Setting up a shell (Git Bash), and the commands the tasks call by name:

```bash
export JAVA_HOME='C:\Program Files\Eclipse Adoptium\jdk-21.0.13.10002-hotspot' ANDROID_HOME="$USERPROFILE\\Android\\Sdk"
# PHONE <TestClass>: one test class
cd android && ./gradlew --console=plain testDebugUnitTest --tests 'app.tether.phone.<TestClass>'
# PHONE ALL: everything, with the real core
cd android && ./gradlew --console=plain --continue lintRelease testDebugUnitTest -PhostNativeTest=true
# RUST ALL
cargo test --workspace --locked --no-fail-fast
cargo clippy -p tether-link -p tether-control --all-targets --locked -- -D warnings
```

K below stands for `android/app/src/main/kotlin/app/tether/phone`, T for `android/app/src/test/kotlin/app/tether/phone`.

## Review Focus

1. A finger rests on the pad for a second and then moves, with Smooth pointer on: the pointer starts at once, not after a long glide. (Task 2, `a_rest_before_a_move_does_not_count`)
2. The link drops in the middle of a pinch: Ctrl is not left held, and the next pinch presses it again. (Task 2, `a_link_lost_while_pinching_leaves_no_ctrl_behind`)
3. A stored choice is damaged or of the wrong type: the Keys screen opens with the defaults. (Task 3, `a_damaged_store_reads_as_the_defaults`)
4. The phone is turned while Arrange is open: the draft is still there. (Task 6, `turning_the_phone_keeps_the_draft`)
5. The notice is cleared while sync is being switched off: it does not come back. (Task 10, `a_clear_that_comes_after_the_end_shows_nothing`)

## Order

```
0 base ─┬─ 1 PC glide ────────────────────────────┐
        ├─ 2 touch logic ─┬─ 4 rows ─ 5 panel ─ 6 arrange ─┤
        ├─ 3 layout data ─┘                        ├─ 11 finish
        │        2 ───────── 7 picker ─ 8 full screen ─────┤
        └─ 9 trial on the phone ─ 10 notice ───────┘
```

Tasks in different lanes may be written at the same time, each in its own git worktree; their builds still run one after another. They share two files: `ScreenshotTest.kt` (each only adds tests) and `KeysTab.kt` (task 7 adds two lines); the lead merges those. Tasks 4 to 6 touch `ui/keys`, 7 and 8 touch `ui/screen`, 10 touches `clip`. Lane 4 to 6 and lane 7 to 8 start only after task 2 is merged, as it edits files of both. The lines of `ToolsNativeTest` in task 2 pass only once task 1 is merged too, as they run against the real core.

---

### Task 0: The base branch

**Files:** the seven changed files of branch `fix-windows-tests`; the two specs and this plan.

- [ ] **Step 1:** In the worktree `tether-tests`, commit the reviewed test fixes (tests and build setup only):

```bash
git add .gitattributes android/app/build.gradle.kts android/app/src/test crates/tether-control/tests crates/tether-link/tests
git status -s   # nothing else may be listed
git commit -m "Tests: run on Windows as they do on Linux"
```

- [ ] **Step 2:** In `tether`, make the branch and add the documents:

```bash
git switch -c touchpad-0.8 fix-windows-tests
git add docs/superpowers && git commit -m "Specs and plan for the touchpad, the preview and the notification"
```

- [ ] **Step 3:** RUST ALL and PHONE ALL. Expected: 371 Rust tests pass, 1 ignored; 527 phone tests pass; lint has 0 errors.

---

### Task 1: The PC spreads a move, and knows the middle button

**Files:**
- Create: `crates/tether-control/src/glide.rs`, `crates/tether-control/tests/smooth.rs`
- Modify: `crates/tether-link/src/types.rs`, `crates/tether-control/src/{lib,input,controller}.rs`, `crates/tether-control/src/windows/input.rs`, `crates/tether-link/examples/fake-pc.rs:217`, `docs/phone-keys.md`
- Modify (only `over: None` added to `InputEvent::Move`): `crates/tether-control/tests/{held_keys,phone}.rs`, `crates/tether-link/tests/link.rs`

**Interfaces:**
- Produces (Rust): `InputEvent::Move { dx: i32, dy: i32, over: Option<u16> }`, `tether_link::types::MAX_OVER: u16 = 1_000`, `State.smooth: bool`, `State.middle: bool`, `MouseButton::Middle`, `Controller::gliding(&self) -> bool`.
- Produces (JSON, for task 2): `{"do":"move","dx":1,"dy":2,"over":180}`; `"smooth":true` and `"middle":true` in the state; `{"do":"click","button":"middle"}`.

- [ ] **Step 1: Write the failing tests for the arithmetic.** At the end of the new `glide.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_whole_way_is_made_and_no_pixel_more() {
        let start = Instant::now();
        let mut glide = Glide::new((141, -33), 100, start);
        let mut sum = (0, 0);
        for at in (8..=104).step_by(8) {
            let (x, y) = glide.step(start + ms(at));
            assert!((0..=13).contains(&x) && (-4..=0).contains(&y), "{x} {y} is a jump");
            sum = (sum.0 + x, sum.1 + y);
        }
        assert_eq!(sum, (141, -33));
        assert!(glide.done());
    }

    #[test]
    fn it_never_takes_longer_than_200_ms() {
        let start = Instant::now();
        let mut glide = Glide::new((500, 0), 1_000, start);
        assert_eq!(glide.step(start + ms(200)), (500, 0));
        assert!(glide.done());
    }

    #[test]
    fn what_is_left_and_what_is_new_are_made_together() {
        let start = Instant::now();
        let mut glide = Glide::new((100, 0), 100, start);
        assert_eq!(glide.step(start + ms(50)), (50, 0));
        glide.add((30, 10), 40, start + ms(50));
        assert_eq!(glide.rest(), (80, 10));
        assert_eq!(glide.step(start + ms(90)), (80, 10));
        assert!(glide.done());
    }

    #[test]
    fn a_quick_move_is_not_spread() {
        assert!(!Glide::spreads(0) && !Glide::spreads(15));
        assert!(Glide::spreads(16));
    }
}
```

- [ ] **Step 2:** Add `mod glide;` to `lib.rs`. Run `cargo test -p tether-control --locked glide`. Expected: does not compile, `Glide` is not there.

- [ ] **Step 3: Write `glide.rs`** above the tests:

```rust
//! One move of the pointer spread over the time the finger took for it.
//!
//! On a slow link the phone's moves arrive as a few large ones, and the pointer would
//! skip. Plain arithmetic: whoever uses it says what time it is.

use std::time::{Duration, Instant};

/// Under this a move is made at once, so at home nothing trails.
const LEAST: Duration = Duration::from_millis(16);
/// The pointer is never later than this.
const MOST: Duration = Duration::from_millis(200);
pub const STEP: Duration = Duration::from_millis(8);

pub struct Glide {
    all: (i32, i32),
    given: (i32, i32),
    from: Instant,
    time: Duration,
}

impl Glide {
    /// Whether a move that took `over` milliseconds is spread at all.
    pub fn spreads(over: u16) -> bool {
        Duration::from_millis(over.into()) >= LEAST
    }

    pub fn new(all: (i32, i32), over: u16, now: Instant) -> Self {
        Glide { all, given: (0, 0), from: now, time: Duration::from_millis(over.into()).clamp(LEAST, MOST) }
    }

    /// One more move: what is left and what is new share the new time, so the pointer
    /// never falls further behind.
    pub fn add(&mut self, (dx, dy): (i32, i32), over: u16, now: Instant) {
        let (x, y) = self.rest();
        *self = Glide::new((x.saturating_add(dx), y.saturating_add(dy)), over, now);
    }

    /// How far to go now.
    pub fn step(&mut self, now: Instant) -> (i32, i32) {
        let part = (now.saturating_duration_since(self.from).as_secs_f64() / self.time.as_secs_f64()).min(1.0);
        let at = |all: i32| (f64::from(all) * part) as i32;
        let next = (at(self.all.0), at(self.all.1));
        let by = (next.0 - self.given.0, next.1 - self.given.1);
        self.given = next;
        by
    }

    pub fn rest(&self) -> (i32, i32) {
        (self.all.0 - self.given.0, self.all.1 - self.given.1)
    }

    pub fn done(&self) -> bool {
        self.given == self.all
    }
}
```

- [ ] **Step 4:** Run the same command. Expected: 4 pass.

- [ ] **Step 5: The message.** In `types.rs`:

```rust
    /// Move the pointer by this much.
    Move {
        dx: i32,
        dy: i32,
        /// How many milliseconds the finger took: the PC spreads the move over them.
        /// Left out, it is made at once. Only for a PC whose [`State::smooth`] is true.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        over: Option<u16>,
    },
```

```rust
/// Longest time one pointer move may say it took, in milliseconds.
pub const MAX_OVER: u16 = 1_000;
```

```rust
            InputEvent::Move { dx, dy, over } => {
                dx.unsigned_abs() <= MAX_MOVE as u32
                    && dy.unsigned_abs() <= MAX_MOVE as u32
                    && over.is_none_or(|o| o <= MAX_OVER)
            }
```

In `State`, under `modifiers`:

```rust
    /// The PC can spread a pointer move over the time it took (`over` of
    /// [`InputEvent::Move`]).
    pub smooth: bool,
    /// The PC has a middle mouse button ([`MouseButton::Middle`]).
    pub middle: bool,
```

`MouseButton` gets `Middle,` after `Right,`.

In `controller.rs` under `modifiers: input,` add `smooth: input,` and `middle: input,`; in `fake-pc.rs` under `modifiers: true,` add `smooth: true,` and `middle: true,`.

In `windows/input.rs`, import `MOUSEEVENTF_MIDDLEDOWN` and `MOUSEEVENTF_MIDDLEUP` and add to `flags`:

```rust
        (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
        (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
```

In `input.rs`, the last arm of `physical` becomes

```rust
        // Windows swaps only the outer two.
        (button, _) => button,
```

 Add `over: None` to each `InputEvent::Move { .. }` built in the three test files above. In `link.rs`, add to the refused list in `bad_replayed_and_unpaired_input_is_refused`:

```rust
        vec![InputEvent::Move { dx: 1, dy: 0, over: Some(1_001) }],
```

- [ ] **Step 6: Write the failing tests over the real link**, `tests/smooth.rs`:

```rust
//! Moves spread over time: a real phone session against the real controller, with a
//! pretend PC that writes down what it would do.

mod common;

use std::time::{Duration, Instant};

use common::*;
use tether_link::types::{Blocked, InputEvent, MouseButton};
use tether_link::Handler;

#[test]
fn the_middle_button_is_clicked_also_when_the_others_are_swapped() {
    let mut rig = rig();
    assert!(rig.session.state().unwrap().middle);
    let middle = InputEvent::Click { button: MouseButton::Middle };
    rig.session.input(vec![middle.clone()]).unwrap();
    rig.pc.pc().swapped = true;
    rig.session.input(vec![middle]).unwrap();
    assert_eq!(rig.pc.take_input(), ["Middle click", "Middle click"]);
}

fn glide(dx: i32, over: u16) -> InputEvent {
    InputEvent::Move { dx, dy: 0, over: Some(over) }
}

const CLICK: InputEvent = InputEvent::Click { button: MouseButton::Left };

/// How far the pointer went, and in how many moves.
fn way(input: &[String]) -> (i32, usize) {
    let moves: Vec<i32> = input
        .iter()
        .filter_map(|l| l.strip_prefix("move "))
        .map(|l| l.split(' ').next().unwrap().parse().unwrap())
        .collect();
    (moves.iter().sum(), moves.len())
}

#[test]
fn a_slow_move_is_spread_and_the_phone_does_not_wait_for_it() {
    let mut rig = rig();
    assert!(rig.session.state().unwrap().smooth);
    let asked = Instant::now();
    rig.session.input(vec![glide(300, 150)]).unwrap();
    assert!(asked.elapsed() < Duration::from_millis(100), "the answer came after the glide");
    wait_until(|| !rig.controller.gliding());
    let (far, moves) = way(&rig.pc.input());
    assert_eq!(far, 300);
    assert!(moves >= 4, "only {moves} moves");
}

#[test]
fn without_a_time_or_with_a_short_one_it_is_made_at_once() {
    let mut rig = rig();
    rig.session.input(vec![InputEvent::Move { dx: 9, dy: 0, over: None }, glide(5, 15)]).unwrap();
    assert_eq!(rig.pc.take_input(), ["move 9 0", "move 5 0"]);
    assert!(!rig.controller.gliding());
}

#[test]
fn a_click_lands_where_the_pointer_was_sent() {
    let mut rig = rig();
    rig.session.input(vec![glide(200, 200), CLICK]).unwrap();
    let input = rig.pc.input();
    assert_eq!(input.last().unwrap(), "Left click");
    assert_eq!(way(&input).0, 200);
    wait_until(|| !rig.controller.gliding());
    assert_eq!(rig.pc.input().last().unwrap(), "Left click", "it moved after the click");
}

#[test]
fn moves_that_keep_coming_do_not_pile_up() {
    let mut rig = rig();
    for _ in 0..10 {
        rig.session.input(vec![glide(40, 200)]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    let last = Instant::now();
    wait_until(|| !rig.controller.gliding());
    assert!(last.elapsed() < Duration::from_millis(350));
    assert_eq!(way(&rig.pc.input()).0, 400);
}

#[test]
fn after_a_removal_the_pointer_stays_where_it_is() {
    let mut rig = rig();
    rig.session.input(vec![glide(4_000, 200)]).unwrap();
    std::thread::sleep(Duration::from_millis(30));
    rig.controller.forget_phone(rig.phone.fingerprint());
    let then = rig.pc.input();
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(rig.pc.input(), then);
    assert!(way(&then).0 < 4_000);
    assert!(!rig.controller.gliding());
}

#[test]
fn a_lost_connection_a_newer_one_and_the_end_of_tether_drop_the_rest() {
    let rig = rig();
    let phone = rig.phone.fingerprint();
    let far = |rig: &Rig| way(&rig.pc.take_input()).0;
    let stops: [&dyn Fn(); 3] = [
        &|| rig.controller.input_ended(phone, 7),
        &|| drop(rig.controller.input(phone, 8, &[])),
        &|| rig.controller.stop(),
    ];
    for (i, stop) in stops.iter().enumerate() {
        let connection = [7, 7, 9][i];
        rig.controller.input(phone, connection, &[glide(4_000, 200)]).unwrap();
        stop();
        wait_until(|| !rig.controller.gliding());
        std::thread::sleep(Duration::from_millis(30));
        assert!(far(&rig) < 4_000, "stop {i} let it finish");
    }
}

#[test]
fn a_locked_pc_drops_it() {
    let rig = rig();
    rig.controller.input(rig.phone.fingerprint(), 1, &[glide(4_000, 200)]).unwrap();
    rig.pc.pc().front = Some(Blocked::LockScreen);
    wait_until(|| !rig.controller.gliding());
    assert!(way(&rig.pc.input()).0 < 4_000);
}
```

If `input_ended` or `front` is not reachable from the test, use what `held_keys.rs` uses for the same thing; the assertions stay.

- [ ] **Step 7:** Run `cargo test -p tether-control --locked --test smooth`. Expected: does not compile, `gliding` is not there.

- [ ] **Step 8: Glide in `input.rs`.** Add `use crate::glide::{Glide, STEP};` and:

```rust
/// A move on its way.
struct Gliding {
    phone: Fingerprint,
    connection: u64,
    glide: Glide,
}
```

In `State`: `glide: Option<Gliding>,` and `/// A thread is making it.` `gliding: bool,`. In `impl State`:

```rust
    /// Make the rest of the move now: what comes next happens where it leads.
    fn finish<M: Machine>(&mut self, machine: &M) {
        let rest = self.glide.take().map(|g| g.glide.rest());
        if let Some((x, y)) = rest.filter(|r| *r != (0, 0)) {
            let _ = machine.mouse_move(x, y);
        }
    }

    fn spread<M: Machine>(&mut self, machine: &M, phone: Fingerprint, connection: u64, by: (i32, i32), over: u16) {
        let now = Instant::now();
        if let Some(g) = self.glide.as_mut().filter(|g| g.phone == phone && g.connection == connection) {
            return g.glide.add(by, over, now);
        }
        self.finish(machine);
        self.glide = Some(Gliding { phone, connection, glide: Glide::new(by, over, now) });
    }
```

As the first line of `let_go_all`:

```rust
        // Dropped, not finished: whoever sent it has no more say.
        self.glide.take_if(|g| which(g.phone, g.connection));
```

In `apply`, right after `let locked = …;`:

```rust
            if locked {
                state.glide = None;
            } else if !matches!(event, InputEvent::Move { over: Some(over), .. } if Glide::spreads(*over)) {
                state.finish(machine);
            }
```

The arm for a move:

```rust
                InputEvent::Move { dx, dy, over } => match over {
                    Some(over) if Glide::spreads(*over) => {
                        state.spread(machine, phone, connection, (*dx, *dy), *over);
                        Ok(())
                    }
                    _ => machine.mouse_move(*dx, *dy),
                },
```

`Applied` gets `/// A move is on its way and nothing makes it: the caller starts [`Input::glide`].` `pub glide: bool`. Where `watch` is worked out:

```rust
        let glide = state.glide.is_some() && !state.gliding;
        state.gliding |= glide;
```

and both places that build `Applied` say it (`glide: false` for a closed one). New in `impl Input`:

```rust
    pub fn gliding(&self) -> bool {
        self.state().gliding
    }

    /// Make the move that is on its way, a little at a time. Returns when it is made.
    pub fn glide<M: Machine>(&self, machine: &M) {
        loop {
            // Not under the lock, and precise: a wait on `changed` is late by up to 16 ms on Windows.
            std::thread::sleep(STEP);
            let mut state = self.state();
            if machine.input_blocked(false) == Some(Blocked::LockScreen) {
                state.glide = None;
            }
            let step = state.glide.as_mut().map(|g| (g.glide.step(Instant::now()), g.glide.done()));
            let sent = match step {
                Some(((0, 0), _)) | None => Ok(()),
                Some(((x, y), _)) => machine.mouse_move(x, y),
            };
            if sent.is_err() || step.is_none_or(|(_, done)| done) {
                state.glide = None;
                state.gliding = false;
                return;
            }
        }
    }

    /// The gliding thread could not be started: the move is made at once.
    pub fn unglided<M: Machine>(&self, machine: &M) {
        let mut state = self.state();
        state.finish(machine);
        state.gliding = false;
    }
```

In `controller.rs`, `input`, after the block for `applied.watch`:

```rust
        if applied.glide {
            let gliding = inner.clone();
            let started = std::thread::Builder::new()
                .name("control-glide".into())
                .spawn(move || gliding.input.glide(&gliding.machine));
            if started.is_err() {
                inner.input.unglided(&inner.machine);
            }
        }
```

and beside `watching`:

```rust
    /// Whether a pointer move is being spread now.
    pub fn gliding(&self) -> bool {
        self.inner.input.gliding()
    }
```

- [ ] **Step 9:** Run `cargo test -p tether-control --locked --test smooth`. Expected: 8 pass. Run it five times: it must never fail.

- [ ] **Step 10:** `docs/phone-keys.md` gets two sections at its end:

```markdown
## Smooth pointer (PC 0.11.0)

`State` gets `"smooth": true`. Only then the phone may say how long a move took:

`{"do":"move","dx":140,"dy":-32,"over":180}`

`over` is in milliseconds, 0 to 1000. The PC spreads the move over that time, at most
200 ms; under 16 ms, or without `over`, it is made at once. Anything but another such
move first makes the rest of it at once, so a click lands where the pointer was sent. The
answer does not wait for it. The rest is dropped when the phone is removed, its connection
ends or a newer one speaks, the PC is locked or Tether closes.

## Middle button (PC 0.11.0)

`State` gets `"middle": true`. Only then the phone may name the button `middle`, in
`click` and in `button`: `{"do":"click","button":"middle"}`.
```

- [ ] **Step 11:** RUST ALL. Expected: all pass, clippy says nothing. Commit: `git commit -am "PC: spread a pointer move over the time the finger took, and click the middle button"` (add the two new files first).

---

### Task 2: What the fingers mean: sensitivity, pinch, middle click, time

**Files:**
- Modify: `K/input/Touchpad.kt`, `K/input/InputEvents.kt`, `K/input/Modifiers.kt`, `K/input/InputSession.kt`, `K/link/Answers.kt`, `K/ui/keys/KeysScreen.kt`, `K/ui/keys/KeysTab.kt`, `K/ui/screen/FullScreen.kt`, `K/ui/screen/ScreenPreview.kt`
- Test: `T/InputTest.kt`, `T/ModifierTest.kt`, `T/ToolsScreenTest.kt`

**Interfaces:**
- Consumes: the JSON of task 1.
- Produces:
  - `InputEvent.Move(dx: Int, dy: Int, over: Int = 0)`, `Limits.OVER = 1_000`
  - `interface Zoom { fun allowed(): Boolean; fun by(notches: Int); fun done() }` in `app.tether.phone.input`
  - `Touchpad(out, later, dragStarted = {}, sensitivity: () -> Float = { 1f }, zoom: () -> Zoom? = { null }, middle: () -> Boolean = { false })`
  - `MouseButton.Middle("middle")`
  - `InputSession.smooth: Boolean` (var) and `InputSession.zoom: Zoom`
  - `PcState.smooth: Boolean`, `PcState.middle: Boolean`
  - `class TouchFeel(val sensitivity: Float = 1f, val zoom: Zoom? = null, val middle: Boolean = false)` in `K/ui/keys/KeysScreen.kt`; `KeysScreen(…, feel: TouchFeel = TouchFeel())`, `FullActions.feel`, `ScreenPreview(…, feel: TouchFeel = TouchFeel())`

- [ ] **Step 1: Write the failing tests.** In `TouchpadTest` of `InputTest.kt`:

```kotlin
    private class Zooms(var can: Boolean = true) : Zoom {
        val said = mutableListOf<Int>()
        var ended = 0
        override fun allowed() = can
        override fun by(notches: Int) { said += notches }
        override fun done() { ended++ }
    }

    private fun zooming(zooms: Zoom?) = Touchpad({ sent.add(it) }, { _, _ -> ({}) }, zoom = { zooms })

    /** Two fingers 100 dp apart; in each step the second goes by [dx] and both by [dy]. */
    private fun Touchpad.two(steps: Int, dx: Float, dy: Float) {
        down(1, 100f, 100f, 0)
        down(2, 200f, 100f, 10)
        for (step in 1..steps) {
            move(1, 100f, 100f + dy * step, 10L + step * 16)
            move(2, 200f + dx * step, 100f + dy * step, 10L + step * 16)
        }
    }

    @Test
    fun spreading_two_fingers_zooms_in_and_closing_them_zooms_out() {
        val zooms = Zooms()
        // One finger rests; the other goes 60 dp away: two notches of 24 dp, and a rest.
        zooming(zooms).run { two(6, dx = 10f, dy = 0f); up(1, 200); up(2, 210) }
        assertEquals(2, zooms.said.sum())
        assertEquals(1, zooms.ended)
        zooming(zooms.apply { said.clear() }).two(6, dx = -10f, dy = 0f)
        assertEquals(-2, zooms.said.sum())
        assertTrue("neither scrolls nor clicks", sent.isEmpty())
    }

    @Test
    fun a_scroll_starts_as_early_as_before_and_never_turns_into_a_zoom() {
        val zooms = Zooms()
        val pad = zooming(zooms)
        pad.two(1, dx = 0f, dy = 7f)
        assertTrue(sent.single() is Scroll)
        pad.move(1, 100f, 107f, 50)
        pad.move(2, 300f, 107f, 50)
        assertTrue(zooms.said.isEmpty())
    }

    @Test
    fun fingers_one_above_the_other_scroll_even_when_fast() {
        // The first of the two is told first: their distance changes only for that moment.
        val zooms = Zooms()
        zooming(zooms).run {
            down(1, 100f, 100f, 0); down(2, 100f, 200f, 10)
            move(1, 100f, 140f, 26); move(2, 100f, 240f, 26)
        }
        assertTrue(zooms.said.isEmpty())
        assertTrue(sent.all { it is Scroll } && sent.isNotEmpty())
    }

    @Test
    fun a_zoom_stays_a_zoom_and_ends_with_the_first_finger_a_third_one_or_a_cancel() {
        val ends = listOf<Touchpad.() -> Unit>({ up(1, 300) }, { down(3, 0f, 0f, 300) }, { cancel() })
        ends.forEach { end ->
            val zooms = Zooms()
            zooming(zooms).run {
                two(3, dx = 10f, dy = 0f)
                move(1, 100f, 190f, 250); move(2, 230f, 190f, 250)
                end()
            }
            assertEquals(1, zooms.ended)
        }
        assertTrue(sent.none { it is Scroll })
    }

    @Test
    fun where_zooming_is_not_possible_two_fingers_only_scroll() {
        for (zooms in listOf(null, Zooms(can = false))) {
            sent.clear()
            zooming(zooms).two(6, dx = 0f, dy = 10f)
            assertTrue(sent.isNotEmpty() && sent.all { it is Scroll })
            assertTrue(zooms?.said.orEmpty().isEmpty())
        }
    }

    /** Three fingers down one after the other; the last slides by [slide]; all up at [end]. */
    private fun three(can: Boolean = true, slide: Float = 0f, end: Long = 200, before: Touchpad.() -> Unit = {}) {
        sent.clear()
        Touchpad({ sent.add(it) }, { _, _ -> ({}) }, middle = { can }).run {
            down(1, 100f, 100f, 0)
            down(2, 200f, 100f, 15)
            before()
            down(3, 300f, 100f, 30)
            move(3, 300f + slide, 100f, 60)
            listOf(1L, 3L, 2L).forEach { up(it, end) }
        }
    }

    @Test
    fun three_fingers_tapped_are_a_middle_click() {
        three()
        assertEquals(listOf<InputEvent>(Click(MouseButton.Middle)), sent)
        three(slide = 5f)
        assertEquals(listOf<InputEvent>(Click(MouseButton.Middle)), sent)
    }

    @Test
    fun three_fingers_that_slide_stay_are_joined_or_came_late_click_nothing() {
        three(slide = 10f)
        assertTrue("slid", sent.isEmpty())
        three(end = 301)
        assertTrue("stayed", sent.isEmpty())
        three { down(4, 10f, 10f, 20) }
        assertTrue("a fourth", sent.isEmpty())
        three { move(1, 100f, 120f, 25); move(2, 200f, 120f, 25) }
        assertTrue("scrolling already", sent.all { it is Scroll })
        three(can = false)
        assertTrue("an older PC", sent.isEmpty())
    }

    @Test
    fun sensitivity_multiplies_the_way_and_loses_no_slow_step() {
        fun far(of: Float) = PointerSpeed { of }.let { s -> (1..100).sumOf { s.move(0.3f, 0f, 16)?.dx ?: 0 } }
        assertTrue(far(1f) in 34..37)
        assertTrue(far(0.5f) in 17..18)
        assertTrue(far(2f) in 70..73)
    }

    @Test
    fun a_rest_before_a_move_does_not_count() {
        val speed = PointerSpeed()
        assertEquals(16, speed.move(10f, 0f, 16)!!.over)
        assertEquals(PointerSpeed.LONGEST, speed.move(10f, 0f, 2_000)!!.over.toLong())
    }
```

In `QueueTest`:

```kotlin
    @Test
    fun the_time_of_moves_that_become_one_adds_up_to_a_limit() {
        assertEquals(listOf<InputEvent>(Move(3, 0, 24)), queue(Move(1, 0, 8), Move(2, 0, 16)).take())
        val long = InputQueue().apply { repeat(100) { add(Move(1, 0, 40)) } }
        assertEquals(listOf<InputEvent>(Move(100, 0, Limits.OVER)), long.take())
        assertEquals("""[{"do":"move","dx":1,"dy":2,"over":8}]""", listOf(Move(1, 2, 8)).toJson())
        assertEquals("""[{"do":"move","dx":1,"dy":2}]""", listOf(Move(1, 2)).toJson())
    }
```

In `InputSessionTest`:

```kotlin
    @Test
    fun the_time_of_a_move_is_told_only_when_smooth_is_on() = test { session ->
        session.send(listOf(Move(5, 0, 16)))
        runCurrent()
        session.smooth = true
        session.send(listOf(Move(5, 0, 16)))
        runCurrent()
        assertEquals(listOf(json(Move(5, 0)), json(Move(5, 0, 16))), port.messages)
    }
```

In `ModifierTest`, where `Wire` is the pretend PC (join the messages with `wire.messages.joinToString("")`):

```kotlin
    private fun json(vararg events: InputEvent) = events.toList().toJson()

    @Test
    fun a_pinch_holds_ctrl_only_while_it_lasts() = test { session ->
        session.zoom.by(1)
        session.zoom.by(1)
        session.zoom.done()
        runCurrent()
        assertEquals(json(Hold(Ctrl, true), Scroll(240), Hold(Ctrl, false)), wire.messages.single())
        // Not zoomed at all: nothing to let go.
        session.zoom.done()
        runCurrent()
        assertEquals(1, wire.messages.size)
    }

    @Test
    fun a_ctrl_that_is_on_is_used_and_not_taken_away() = test { session ->
        session.tap(Ctrl); session.tap(Ctrl) // locked
        session.zoom.by(1)
        session.zoom.done()
        session.lifted()
        runCurrent()
        assertEquals(json(Hold(Ctrl, true), Scroll(120)), wire.messages.single())
        assertEquals(Latch.Locked, session.ui.value.mods[Ctrl])
    }

    @Test
    fun a_once_is_used_up_by_a_pinch() = test { session ->
        session.tap(Ctrl)
        session.zoom.by(-1)
        session.zoom.done()
        session.lifted()
        runCurrent()
        assertEquals(json(Hold(Ctrl, true), Scroll(-120), Hold(Ctrl, false)), wire.messages.single())
    }

    @Test
    fun another_toggle_leaves_two_fingers_to_scrolling() = test { session ->
        assertEquals(true, session.zoom.allowed())
        session.tap(Alt)
        assertEquals(false, session.zoom.allowed())
    }

    @Test
    fun a_link_lost_while_pinching_leaves_no_ctrl_behind() = test { session ->
        wire.fail = LinkCode.Unreachable
        session.zoom.by(1)
        runCurrent()
        wire.fail = null
        wire.messages.clear()
        advanceTimeBy(5_000)
        session.zoom.by(1)
        session.zoom.done()
        runCurrent()
        assertEquals(json(Hold(Ctrl, true), Scroll(120), Hold(Ctrl, false)), wire.messages.single())
    }
```

In `ToolsNativeTest.kt`, against the real core, after the line that checks `state.modifiers`:

```kotlin
            assertEquals(true to true, state.smooth to state.middle)
```

and in its first list of events, `InputEvent.Move(3, -1, 16)` in place of `InputEvent.Move(3, -1)` and, after the click with the right button, `InputEvent.Click(MouseButton.Middle)` (the expected names then have two `"click"`). In `InputTest.kt`:

```kotlin
class OlderPcTest {
    @Test
    fun a_pc_that_does_not_say_so_can_neither_smooth_nor_middle_click() {
        assertEquals(false to false, PcState().smooth to PcState().middle)
        val kept = Answers.storedState(PcState(smooth = true, middle = true).toJson())!!
        assertEquals(true to true, kept.smooth to kept.middle)
    }
}
```

In `KeysScreenTest` of `ToolsScreenTest.kt`, through Compose's real pointer events:

```kotlin
    @Test
    fun a_pinch_on_the_pad_zooms() {
        var total = 0
        val zoom = object : Zoom {
            override fun allowed() = true
            override fun by(notches: Int) { total += notches }
            override fun done() = Unit
        }
        compose.setContent {
            TetherTheme(dark = true) { KeysScreen(ui, { sent += it }, feel = TouchFeel(zoom = zoom)) }
        }
        compose.onNodeWithTag("touchpad").performTouchInput {
            pinch(center - Offset(40f, 0f), center - Offset(200f, 0f), center + Offset(40f, 0f), center + Offset(200f, 0f))
        }
        compose.waitForIdle()
        assertTrue("$total", total >= 3)
        assertTrue(sent.none { it is Scroll })
    }
```

- [ ] **Step 2:** PHONE InputTest-classes: `--tests '*TouchpadTest' --tests '*QueueTest' --tests '*InputSessionTest' --tests '*ModifierTest' --tests '*KeysScreenTest'`. Expected: does not compile, `Zoom` is not there.

- [ ] **Step 3: `InputEvents.kt`.** `Limits` gets `const val OVER = 1_000`. The move:

```kotlin
    /** [over]: how many milliseconds the finger took. 0 says nothing of it. */
    data class Move(val dx: Int, val dy: Int, val over: Int = 0) : InputEvent
```

In `event`: after `put("dy", event.dy)` of a move, `if (event.over > 0) put("over", event.over)`. In `InputQueue.add`:

```kotlin
                val over = event.over.coerceIn(0, Limits.OVER)
                if (last is InputEvent.Move && fits(last.dx + dx, Limits.MOVE) && fits(last.dy + dy, Limits.MOVE)) {
                    events.removeLast()
                    put(InputEvent.Move(last.dx + dx, last.dy + dy, (last.over + over).coerceAtMost(Limits.OVER)))
                } else {
                    put(InputEvent.Move(dx, dy, over))
                }
```

- [ ] **Step 4: `Touchpad.kt`.**

```kotlin
/** What two fingers that spread or close ask for. */
interface Zoom {
    /** Whether it would zoom now; otherwise two fingers only scroll. */
    fun allowed(): Boolean
    /** Wheel notches, in when positive. */
    fun by(notches: Int)
    /** The fingers are done with it. */
    fun done()
}
```

`class PointerSpeed(private val sensitivity: () -> Float = { 1f })`; in `move`, `val gain = gain(…) * sensitivity()`, and the last line

```kotlin
        return if (x == 0 && y == 0) null else InputEvent.Move(x, y, millis.coerceIn(0, LONGEST).toInt())
```

with `/** What a finger did before it moved again is not part of the move. */ const val LONGEST = 40L` in its companion.

`Touchpad` gets the three parameters of "Produces", `private val speed = PointerSpeed(sensitivity)`, `Zoom` and `Three` in `Mode`, and in `Finger` `var startX`, `var startY`. New members:

```kotlin
    /** The zoom under way, and the distance its next notch is counted from. */
    private var zooming: Zoom? = null
    private var apart = 0f

    /** Both fingers, once each has been heard of for this moment: they are told one after the other. */
    private fun both(at: Long): Pair<Finger, Finger>? =
        fingers.values.takeIf { it.size == 2 && it.all { f -> f.at == at } }?.let { it.first() to it.last() }

    private fun decide(at: Long) {
        val zoom = zoom()?.takeIf { it.allowed() }
        val (a, b) = both(at) ?: return
        val before = hypot(a.startX - b.startX, a.startY - b.startY)
        val wentX = (a.x - a.startX + b.x - b.startX) / 2
        val wentY = (a.y - a.startY + b.y - b.startY) / 2
        when {
            zoom != null && abs(hypot(a.x - b.x, a.y - b.y) - before) >= ZOOM_SLOP -> {
                mode = Mode.Zoom
                zooming = zoom
                apart = before
                turn(at)
            }
            // Without a zoom to tell it from, either finger is enough, as it always was.
            hypot(wentX, wentY) > SLOP || zoom == null && (a.travelled() > SLOP || b.travelled() > SLOP) -> {
                mode = Mode.Scroll
                wheel.drag(wentY)?.let(out)
            }
        }
    }

    private fun turn(at: Long) {
        val (a, b) = both(at) ?: return
        val notches = ((hypot(a.x - b.x, a.y - b.y) - apart) / ZOOM_NOTCH).toInt()
        if (notches == 0) return
        apart += notches * ZOOM_NOTCH
        zooming?.by(notches)
    }

    private fun zoomDone() {
        zooming?.done()
        zooming = null
    }
```

In `down`, second finger: before `mode = Mode.Two`, `fingers.values.forEach { it.startX = it.x; it.startY = it.y }`. Then, as the next two branches:

```kotlin
            // One more during the tap of three, also after one of them lifted.
            mode == Mode.Three -> mode = Mode.Ignore
            fingers.size == 3 && mode == Mode.Two && middle() -> mode = Mode.Three
```

and the last branch: `fingers.size > 2 && (mode == Mode.Two || mode == Mode.Scroll || mode == Mode.Zoom) -> { zoomDone(); mode = Mode.Ignore }`. In `move`: `Mode.Two -> decide(at)` `Mode.Zoom -> turn(at)` and `Mode.Three -> if (finger.travelled() > SLOP) mode = Mode.Ignore`. In `up`: `Mode.Three -> if (fingers.isEmpty() && at - downAt <= TWO_TAP_MS) out(InputEvent.Click(MouseButton.Middle))` and `Mode.Zoom -> { zoomDone(); mode = Mode.Ignore }`. First line of `cancel`: `zoomDone()`. Companion: `/** Two fingers this much closer or further apart zoom. */ const val ZOOM_SLOP = 12f` and `const val ZOOM_NOTCH = 24f`.

- [ ] **Step 5: `Modifiers.kt`.**

```kotlin
    /** Ctrl is down for a pinch, not for a toggle. */
    private var pinching = false

    /** With another toggle on, Ctrl and the wheel would be some other shortcut. */
    val canZoom get() = latch.none { (key, state) -> key != PcModifier.Ctrl && state != Latch.Off }

    fun zoom(notches: Int): List<InputEvent> {
        val turn = InputEvent.Scroll(notches * Wheel.NOTCH)
        // A Ctrl that is on does it by itself.
        if (latch.getValue(PcModifier.Ctrl) != Latch.Off) return press(again = false) + turn
        pinching = true
        if (!down.add(PcModifier.Ctrl)) return listOf(turn)
        pressed.add(PcModifier.Ctrl)
        return listOf(InputEvent.Hold(PcModifier.Ctrl, true), turn)
    }

    fun zoomDone(): List<InputEvent> {
        if (!pinching) return emptyList()
        pinching = false
        return if (latch.getValue(PcModifier.Ctrl) == Latch.Off) up(PcModifier.Ctrl) else emptyList()
    }
```

`forget()` also sets `pinching = false`.

- [ ] **Step 6: `InputSession.kt` and `Answers.kt`.**

```kotlin
    /** Tell the PC how long moves took. Only for a PC that knows it. */
    @Volatile var smooth = false

    /** Two fingers that spread or close. */
    val zoom = object : Zoom {
        override fun allowed() = synchronized(lock) { !closed && modifiers.canZoom }
        override fun by(notches: Int) = change { modifiers.zoom(notches) }
        override fun done() = change { modifiers.zoomDone() }
    }
```

In `send`, the first line in `forEach`: `val event = if (each is InputEvent.Move && !smooth) each.copy(over = 0) else each` with the lambda's parameter named `each`. `PcState` gets `/** The PC can spread a pointer move over the time it took. */ val smooth: Boolean = false` and `/** The PC has a middle mouse button. */ val middle: Boolean = false`, written and read beside `modifiers` in both places.

- [ ] **Step 7: Hand it to both touchpads.** In `KeysScreen.kt`:

```kotlin
/** How the touch area answers a finger. */
class TouchFeel(
    /** 1 is the usual way. */
    val sensitivity: Float = 1f,
    /** `null` when this PC cannot zoom. */
    val zoom: Zoom? = null,
    /** Whether this PC has a middle button. */
    val middle: Boolean = false,
)
```

`KeysScreen` and `Pad` take `feel: TouchFeel`; in `Pad`: `val currentFeel by rememberUpdatedState(feel)` and `Touchpad(…, sensitivity = { currentFeel.sensitivity }, zoom = { currentFeel.zoom }, middle = { currentFeel.middle })`. The same three arguments in `FullScreenContent` from `current.feel`, with `val feel: TouchFeel = TouchFeel()` in `FullActions` and passed there by `ScreenPreview`. In `KeysTab`:

```kotlin
    val feel = TouchFeel(zoom = session?.zoom?.takeIf { state?.modifiers == true }, middle = state?.middle == true)
```

given to `KeysScreen` and `ScreenPreview`. (Task 5 adds the sensitivity and `session.smooth`.)

- [ ] **Step 8:** Run the tests of step 2. Expected: all pass, the old ones unchanged. Commit: `git commit -am "Phone: pinch to zoom, three fingers for a middle click, sensitivity and the time of a move"`.

---

### Task 3: The layout as data, and where it is kept

**Files:**
- Create: `K/ui/keys/PadLayout.kt`, `K/input/TouchpadPrefs.kt`, `T/PadLayoutTest.kt`

**Interfaces:**
- Produces:
  - `enum class PadRow(val id: String, val label: String, val height: Float)`: `Pad`, `Clicks`, `Modifiers`, `Keys`, `Keyboard`
  - `enum class Strip(val id: String)`: `Left`, `Right`, `Off`
  - `data class PadLayout(order, hidden, padHeight: Int?, strip)` with `visible`, `side()`, `under(rows)`, `fit(room)`, `most(room)`, `moved(row, by)`, `encode()`, `PadLayout.of(order, hidden, height, strip)`, `PadLayout.decode(list)`, constants `DEFAULT_HEIGHT = 330`, `LEAST_HEIGHT = 160`, `ROOMY = 96f`
  - `class Fitted(val rows: List<PadRow>, val pad: Float)`, `fun gap(above: PadRow, below: PadRow): Float`
  - `data class PadSettings(val layout: PadLayout = PadLayout(), val sensitivity: Int = 100, val smooth: Boolean = false)`
  - `class TouchpadPrefs(context: Context) { fun read(): PadSettings; fun save(settings: PadSettings) }`

- [ ] **Step 1: Write the failing tests**, `PadLayoutTest.kt`:

```kotlin
package app.tether.phone

import android.content.Context
import app.tether.phone.input.PadSettings
import app.tether.phone.input.TouchpadPrefs
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.PadRow.Clicks
import app.tether.phone.ui.keys.PadRow.Keyboard
import app.tether.phone.ui.keys.PadRow.Keys
import app.tether.phone.ui.keys.PadRow.Modifiers
import app.tether.phone.ui.keys.PadRow.Pad
import app.tether.phone.ui.keys.Strip
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class PadLayoutTest {
    private val usual = PadLayout()
    private val all = listOf(Pad, Clicks, Modifiers, Keys, Keyboard)

    @Test
    fun unchanged_it_is_the_design_of_before() {
        // 10 + 56 + 10 + 50 + 8 + 46 + 10 + 56
        assertEquals(246f, usual.under(all), 0f)
        val fitted = usual.fit(700f)
        assertEquals(all, fitted.rows)
        assertEquals(330f, fitted.pad, 0f)
        assertEquals(listOf(Keyboard, Modifiers, Keys, Clicks), usual.side())
    }

    @Test
    fun the_area_shrinks_before_a_row_goes() {
        assertEquals(96f, usual.copy(padHeight = 500).fit(246f + 96f).pad, 0f)
        assertEquals(500f, usual.copy(padHeight = 500).fit(900f).pad, 0f)
    }

    @Test
    fun rows_go_in_the_order_of_before_and_the_keyboard_stays() {
        assertEquals(all - Clicks, usual.fit(300f).rows)
        assertEquals(listOf(Pad, Modifiers, Keyboard), usual.fit(230f).rows)
        assertEquals(listOf(Pad, Keyboard), usual.fit(150f).rows)
        // Hidden by the person: not brought back.
        assertEquals(listOf(Pad, Keys), usual.copy(hidden = setOf(Keyboard, Modifiers)).fit(130f).rows)
    }

    @Test
    fun hidden_rows_leave_their_room_and_a_saved_order_holds_everywhere() {
        val mine = PadLayout(listOf(Keyboard, Pad, Modifiers, Clicks, Keys), setOf(Keys))
        assertEquals(listOf(Keyboard, Pad, Modifiers, Clicks), mine.fit(900f).rows)
        assertEquals(listOf(Keyboard, Modifiers, Clicks), mine.side())
        assertEquals(56f + 50f + 56f + 30f, mine.under(mine.visible), 0f)
    }

    @Test
    fun the_area_can_grow_into_what_the_others_leave() {
        assertEquals(454, usual.most(700f))
        // Never less than the least, however small the window.
        assertEquals(PadLayout.LEAST_HEIGHT, usual.most(100f))
    }

    @Test
    fun rows_move_one_place_and_not_past_the_ends() {
        assertEquals(listOf(Clicks, Pad, Modifiers, Keys, Keyboard), usual.moved(Pad, 1).order)
        assertEquals(usual, usual.moved(Pad, -1))
        assertEquals(usual, usual.moved(Keyboard, 1))
    }

    @Test
    fun what_is_unknown_double_or_missing_is_put_right() {
        val odd = PadLayout.of("keys,gamepad,keys,pad", "pad,clicks,moon", 9_000, "top")
        // The missing ones come after the row they usually follow.
        assertEquals(listOf(Keys, Keyboard, Pad, Clicks, Modifiers), odd.order)
        assertEquals(setOf(Clicks), odd.hidden)
        assertEquals(2_000, odd.padHeight)
        assertEquals(Strip.Right, odd.strip)
        assertEquals(160, PadLayout.of(null, null, 3, null).padHeight)
        assertEquals(usual, PadLayout.of(null, null, null, null))
        assertEquals(odd, PadLayout.decode(odd.encode()))
        assertEquals(usual, PadLayout.decode(usual.encode()))
    }

    @Test
    fun choices_are_kept() {
        val context = RuntimeEnvironment.getApplication()
        assertEquals(PadSettings(), TouchpadPrefs(context).read())
        val mine = PadSettings(PadLayout(all.reversed(), setOf(Keys), 420, Strip.Left), 130, true)
        TouchpadPrefs(context).save(mine)
        assertEquals(mine, TouchpadPrefs(context).read())
        TouchpadPrefs(context).save(PadSettings())
        assertEquals(PadSettings(), TouchpadPrefs(context).read())
    }

    @Test
    fun a_damaged_store_reads_as_the_defaults() {
        val context = RuntimeEnvironment.getApplication()
        context.getSharedPreferences("touchpad", Context.MODE_PRIVATE).edit()
            .putInt("order", 4).putString("pad_height", "tall").putString("sensitivity", "x").putInt("smooth", 1)
            .putBoolean("strip", true).putStringSet("hidden", setOf("keys")).commit()
        assertEquals(PadSettings(), TouchpadPrefs(context).read())
        context.getSharedPreferences("touchpad", Context.MODE_PRIVATE).edit().clear().putInt("sensitivity", 999).commit()
        assertEquals(200, TouchpadPrefs(context).read().sensitivity)
    }
}
```

- [ ] **Step 2:** PHONE PadLayoutTest. Expected: does not compile.

- [ ] **Step 3: Write `PadLayout.kt`:**

```kotlin
package app.tether.phone.ui.keys

/** The rows of "Keys & mouse", in the order of the design. [height] in dp; the touch area has its own. */
enum class PadRow(val id: String, val label: String, val height: Float) {
    Pad("pad", "Touch area", 0f),
    Clicks("clicks", "Left and right click", 56f),
    Modifiers("modifiers", "Ctrl, Win, Alt and Shift", 50f),
    Keys("keys", "Start, Esc, Tab, Enter and Delete", 46f),
    Keyboard("keyboard", "Show keyboard", 56f),
}

/** Where the scroll strip is on the touch area. */
enum class Strip(val id: String) { Left("left"), Right("right"), Off("off") }

/** The rows that fit, and how high the touch area is, in dp. */
class Fitted(val rows: List<PadRow>, val pad: Float)

fun gap(above: PadRow, below: PadRow): Float =
    if (setOf(above, below) == setOf(PadRow.Modifiers, PadRow.Keys)) 8f else 10f

/** How the person has arranged the rows. Everything is in dp. */
data class PadLayout(
    val order: List<PadRow> = PadRow.entries,
    val hidden: Set<PadRow> = emptySet(),
    /** `null`: the design's. */
    val padHeight: Int? = null,
    val strip: Strip = Strip.Right,
) {
    val visible get() = order.filter { it !in hidden }

    /** The rows beside the touch area when the phone lies down. */
    fun side(): List<PadRow> =
        (if (order == PadRow.entries) LYING else order).filter { it != PadRow.Pad && it !in hidden }

    /** What [rows] take, without the touch area itself. */
    fun under(rows: List<PadRow>): Float =
        rows.sumOf { it.height.toDouble() }.toFloat() + rows.zipWithNext { a, b -> gap(a, b) }.sum()

    /** What to show in [room]: the touch area gives way first, then rows go. */
    fun fit(room: Float): Fitted {
        val wanted = (padHeight ?: DEFAULT_HEIGHT).toFloat()
        var rows = visible
        if (room - under(rows) >= ROOMY) return Fitted(rows, minOf(wanted, room - under(rows)))
        // A tap on the area clicks too, so the click buttons go first. A shortcut is
        // typed with the keyboard up, so its toggles stay the longest.
        rows = rows - PadRow.Clicks
        for (next in listOf(PadRow.Keys, PadRow.Modifiers)) {
            if (room - under(rows) < SMALLEST) rows = rows - next
        }
        return Fitted(rows, minOf(wanted, room - under(rows)).coerceAtLeast(0f))
    }

    /** The highest the touch area can be made in [room]. */
    fun most(room: Float): Int = (room - under(visible)).toInt().coerceAtLeast(LEAST_HEIGHT)

    fun moved(row: PadRow, by: Int): PadLayout {
        val from = order.indexOf(row)
        val to = from + by
        if (to !in order.indices) return this
        return copy(order = order.toMutableList().apply { add(to, removeAt(from)) })
    }

    fun encode(): List<String> = listOf(
        order.joinToString(",") { it.id }, hidden.joinToString(",") { it.id }, padHeight?.toString().orEmpty(), strip.id,
    )

    companion object {
        const val DEFAULT_HEIGHT = 330
        const val LEAST_HEIGHT = 160
        /** More than any phone has. */
        private const val MOST_HEIGHT = 2_000
        /** With less than this for the touch area, rows go. */
        const val ROOMY = 96f
        private const val SMALLEST = 56f
        private val LYING = listOf(PadRow.Keyboard, PadRow.Modifiers, PadRow.Keys, PadRow.Clicks)

        private fun rows(text: String?) =
            text.orEmpty().split(',').mapNotNull { id -> PadRow.entries.firstOrNull { it.id == id } }.distinct()

        /** From what was stored, whatever it is. */
        fun of(order: String?, hidden: String?, height: Int?, strip: String?): PadLayout {
            val all = rows(order).toMutableList()
            PadRow.entries.forEachIndexed { i, row ->
                if (row !in all) all.add(if (i == 0) 0 else all.indexOf(PadRow.entries[i - 1]) + 1, row)
            }
            return PadLayout(
                all,
                rows(hidden).toSet() - PadRow.Pad,
                height?.coerceIn(LEAST_HEIGHT, MOST_HEIGHT),
                Strip.entries.firstOrNull { it.id == strip } ?: Strip.Right,
            )
        }

        fun decode(from: List<String>) = of(from[0], from[1], from[2].toIntOrNull(), from[3])
    }
}
```

- [ ] **Step 4: Write `TouchpadPrefs.kt`:**

```kotlin
package app.tether.phone.input

import android.content.Context
import android.content.SharedPreferences
import app.tether.phone.ui.keys.PadLayout

/** Everything the person chose for the touchpad. */
data class PadSettings(
    val layout: PadLayout = PadLayout(),
    /** In percent. */
    val sensitivity: Int = 100,
    val smooth: Boolean = false,
)

/** Kept on this phone, for every PC alike. Reading never fails. */
class TouchpadPrefs(context: Context) {
    private val prefs = context.getSharedPreferences("touchpad", Context.MODE_PRIVATE)

    fun read() = PadSettings(
        PadLayout.of(
            get { getString("order", null) },
            get { getString("hidden", null) },
            get { if (contains("pad_height")) getInt("pad_height", 0) else null },
            get { getString("strip", null) },
        ),
        (get { getInt("sensitivity", 100) } ?: 100).coerceIn(50, 200),
        get { getBoolean("smooth", false) } ?: false,
    )

    /** Something of another type under that name is as good as nothing. */
    private fun <T> get(read: SharedPreferences.() -> T?): T? = runCatching { prefs.read() }.getOrNull()

    fun save(settings: PadSettings) = prefs.edit().apply {
        val (order, hidden, _, strip) = settings.layout.encode()
        putString("order", order)
        putString("hidden", hidden)
        settings.layout.padHeight?.let { putInt("pad_height", it) } ?: remove("pad_height")
        putString("strip", strip)
        putInt("sensitivity", settings.sensitivity)
        putBoolean("smooth", settings.smooth)
    }.apply()
}
```

- [ ] **Step 5:** PHONE PadLayoutTest. Expected: 9 pass. Commit both files and the test: `git commit -m "Phone: the touchpad's rows as data, and where the choices are kept"`.

---

### Task 4: The Keys screen is drawn from the layout

**Files:**
- Create: `K/ui/keys/KeyRows.kt`, `T/KeysLayoutTest.kt`
- Modify: `K/ui/keys/KeysScreen.kt`, `K/ui/keys/KeysTab.kt`, `T/ScreenshotTest.kt`

**Interfaces:**
- Consumes: task 2 `TouchFeel`; task 3 `PadLayout`, `PadRow`, `Strip`, `gap`, `PadSettings`, `TouchpadPrefs`.
- Produces: `KeysScreen(…, feel: TouchFeel = TouchFeel(), settings: PadSettings = PadSettings())`. In `KeyRows.kt`, all `internal`: `Pad(enabled, feel, strip, message: Pair<String, Boolean>?, act, lifted)`, `ScrollStrip`, `ClicksRow(enabled, act)`, `ModifiersRow(ui, tap)`, `KeysRow(ui, act, start)`, `KeyboardRow(enabled, typing, onClick)`, `Modifier.dots(colors)`.

- [ ] **Step 1: Write the failing tests**, `KeysLayoutTest.kt`:

```kotlin
package app.tether.phone

import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.dp
import app.tether.phone.input.PadSettings
import app.tether.phone.link.Blocked
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.PadRow.Clicks
import app.tether.phone.ui.keys.PadRow.Keyboard
import app.tether.phone.ui.keys.PadRow.Keys
import app.tether.phone.ui.keys.PadRow.Modifiers
import app.tether.phone.ui.keys.PadRow.Pad
import app.tether.phone.ui.keys.Strip
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class KeysLayoutTest {
    @get:Rule val compose = createComposeRule()

    private fun show(layout: PadLayout, ui: KeysUi = KeysUi("My-PC", enabled = true, modifiers = true)) {
        compose.setContent {
            TetherTheme(dark = true) { KeysScreen(ui, {}, settings = PadSettings(layout)) }
        }
        compose.waitForIdle()
    }

    private fun text(label: String): DpRect = compose.onNodeWithText(label).getUnclippedBoundsInRoot()
    private fun tag(name: String): DpRect = compose.onNodeWithTag(name).getUnclippedBoundsInRoot()

    @Test
    fun the_rows_stand_in_the_saved_order() {
        show(PadLayout(listOf(Keyboard, Keys, Pad, Modifiers, Clicks)))
        val tops = listOf(text("Show keyboard"), text("Esc"), tag("touchpad"), text("Ctrl"), text("Left click"))
        assertEquals(tops.map { it.top }.sorted(), tops.map { it.top })
    }

    @Test
    fun a_hidden_row_is_not_there_and_the_area_has_its_saved_height() {
        show(PadLayout(hidden = setOf(Keys, Modifiers), padHeight = 480))
        compose.onNodeWithText("Esc").assertDoesNotExist()
        compose.onNodeWithText("Ctrl").assertDoesNotExist()
        val pad = tag("touchpad")
        assertEquals(480f, (pad.bottom - pad.top).value, 1f)
    }

    @Test
    fun the_strip_is_on_the_side_that_was_chosen() {
        show(PadLayout(strip = Strip.Left))
        assertEquals(tag("touchpad").left, tag("scroll").left)
    }

    @Test
    fun without_the_strip_a_message_has_the_whole_width() {
        show(PadLayout(strip = Strip.Off), KeysUi("My-PC", enabled = true, blocked = Blocked.AdminWindow))
        compose.onNodeWithTag("scroll").assertDoesNotExist()
        // With a strip it ends more than 48 dp before the edge.
        assertTrue((tag("touchpad").right - tag("banner").right).value < 40)
    }

    @Test
    fun a_message_lies_over_the_area_wherever_that_is() {
        show(
            PadLayout(listOf(Keyboard, Clicks, Modifiers, Keys, Pad), strip = Strip.Left),
            KeysUi("My-PC", enabled = true, modifiers = true, blocked = Blocked.LockScreen),
        )
        val (pad, banner) = tag("touchpad") to tag("banner")
        assertTrue(banner.top > pad.top && banner.bottom < pad.bottom)
        assertTrue("clear of the strip", banner.left >= tag("scroll").right)
    }

    @Test
    @Config(qualifiers = "w823dp-h384dp-land-xhdpi")
    fun lying_down_the_rows_stand_beside_the_area_in_the_saved_order() {
        show(PadLayout(listOf(Clicks, Pad, Keyboard, Modifiers, Keys), setOf(Modifiers)))
        val rows = listOf(text("Left click"), text("Show keyboard"), text("Esc"))
        assertEquals(rows.map { it.top }.sorted(), rows.map { it.top })
        assertTrue(rows.all { it.left > tag("touchpad").right })
        compose.onNodeWithText("Ctrl").assertDoesNotExist()
    }

    @Test
    @Config(qualifiers = "w412dp-h480dp-xhdpi")
    fun with_a_picture_the_hidden_rows_leave_it_their_room() {
        // Nothing of the picture is tested here, only what it may take.
        val seen = mutableListOf<Float>()
        compose.setContent {
            TetherTheme(dark = true) {
                KeysScreen(
                    KeysUi("My-PC", enabled = true, modifiers = true, screen = true), {},
                    settings = PadSettings(PadLayout(hidden = setOf(Clicks, Modifiers, Keys))),
                    preview = {
                        androidx.compose.foundation.layout.BoxWithConstraints { seen += maxHeight.value }
                    },
                )
            }
        }
        compose.waitForIdle()
        assertTrue("${seen.last()}", seen.last() > 180.dp.value)
    }
}
```

- [ ] **Step 2:** PHONE KeysLayoutTest. Expected: does not compile, `settings` is not a parameter.

- [ ] **Step 3: Move the rows.** Cut `Pad`, `ScrollStrip`, `turned`, `HoldButton`, `KeyButton`, `TOGGLE_HEIGHT`, `Toggle` and `Banner` from `KeysScreen.kt` into `KeyRows.kt`, unchanged but for this. `fingers` and `TypingField` stay where they are.

The dots behind the pad become `internal fun Modifier.dots(colors: TetherColors): Modifier = drawBehind { … }` with today's body (use the type `LocalColors` holds), so that Arrange draws the same area.

```kotlin
/** The touch area, with the scroll strip and what there is to say on it. */
@Composable
internal fun Pad(
    enabled: Boolean,
    feel: TouchFeel,
    strip: Strip,
    /** And whether it is Windows that refuses. */
    message: Pair<String, Boolean>?,
    act: (List<InputEvent>) -> Unit,
    lifted: () -> Unit,
)
```

Its last lines, after the `Column` with the tag "touchpad":

```kotlin
        when (strip) {
            Strip.Left -> ScrollStrip(enabled, act, lifted, Modifier.align(Alignment.CenterStart), onLeft = true)
            Strip.Right -> ScrollStrip(enabled, act, lifted, Modifier.align(Alignment.CenterEnd), onLeft = false)
            Strip.Off -> Unit
        }
        if (message != null) Banner(message.first, message.second, strip)
```

`ScrollStrip` mirrors its padding: `start = if (onLeft) 10.dp else 8.dp, end = if (onLeft) 8.dp else 10.dp`. `Banner` takes `strip: Strip` and pads

```kotlin
            // Clear of the scroll strip.
            .padding(
                start = if (strip == Strip.Left) 48.dp else 10.dp, top = 10.dp,
                end = if (strip == Strip.Right) 48.dp else 10.dp,
            )
```

The four rows, from the lambdas in `KeysScreen`:

```kotlin
@Composable
internal fun ClicksRow(enabled: Boolean, act: (List<InputEvent>) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        HoldButton("Left click", MouseButton.Left, enabled, act, Modifier.weight(1f))
        HoldButton("Right click", MouseButton.Right, enabled, act, Modifier.weight(1f))
    }
}

@Composable
internal fun ModifiersRow(ui: KeysUi, tap: (PcModifier) -> Unit) {
    if (ui.modifiers) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PcModifier.entries.forEach { each ->
                Toggle(each, ui.mods[each] ?: Latch.Off, ui.enabled, Modifier.weight(1f)) { tap(each) }
            }
        }
        return
    }
    Box(Modifier.fillMaxWidth().height(TOGGLE_HEIGHT), Alignment.Center) {
        TextUpTo {
            Label(
                "Update Tether on the PC for Ctrl, Win, Alt and Shift.",
                inter(12f, 550, 1.3f), color = LocalColors.current.muted, align = TextAlign.Center, lines = 2,
            )
        }
    }
}

@Composable
internal fun KeysRow(ui: KeysUi, act: (List<InputEvent>) -> Unit, start: () -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        if (ui.modifiers) {
            KeyButton(
                "Start", ui.enabled, Modifier.weight(1f).semantics { contentDescription = "Start menu" }, start,
            )
        }
        listOf("Esc" to PcKey.Escape, "Tab" to PcKey.Tab, "Enter" to PcKey.Enter, "Delete" to PcKey.Delete)
            .forEach { (label, key) ->
                KeyButton(label, ui.enabled, Modifier.weight(1f)) { act(listOf(InputEvent.Key(key))) }
            }
    }
}

@Composable
internal fun KeyboardRow(enabled: Boolean, typing: Boolean, onClick: () -> Unit) {
    Button(
        onClick, Modifier.fillMaxWidth().height(56.dp), kind = ButtonKind.Primary, enabled = enabled, radius = 16.dp,
    ) {
        Glyph(R.drawable.ic_keyboard, 22.dp)
        Label(if (typing) "Hide keyboard" else "Show keyboard", inter(15f, 800), lines = 1)
    }
}
```

- [ ] **Step 4: Draw them from the layout.** In `KeysScreen`, the whole of `BoxWithConstraints(inner.alpha(…)) { … }` becomes:

```kotlin
        BoxWithConstraints(inner.alpha(if (ui.enabled) 1f else FADED)) {
            val row = @Composable { which: PadRow ->
                when (which) {
                    PadRow.Pad -> Pad(ui.enabled, feel, layout.strip, message, ::act) { lifted() }
                    PadRow.Clicks -> ClicksRow(ui.enabled, ::act)
                    PadRow.Modifiers -> ModifiersRow(ui, actions.tap)
                    PadRow.Keys -> KeysRow(ui, ::act) {
                        field.clear()
                        actions.start()
                    }
                    PadRow.Keyboard -> KeyboardRow(ui.enabled, typing) { if (typing) field.hide() else field.show() }
                }
            }
            val short = maxHeight.value - layout.under(layout.visible) < PadLayout.ROOMY
            if (short && maxWidth >= 480.dp) {
                // Lying down: the touch area beside the rows.
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Box(Modifier.weight(1f).fillMaxHeight()) { row(PadRow.Pad) }
                    Column(
                        Modifier.width(280.dp).fillMaxHeight().verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) { layout.side().forEach { row(it) } }
                }
            } else {
                val fitted = layout.fit(maxHeight.value)
                Column {
                    fitted.rows.forEachIndexed { i, each ->
                        if (i > 0) Spacer(Modifier.height(gap(fitted.rows[i - 1], each).dp))
                        key(each) {
                            if (each == PadRow.Pad) {
                                Box(Modifier.fillMaxWidth().height(fitted.pad.dp)) { row(each) }
                            } else {
                                row(each)
                            }
                        }
                    }
                }
            }
        }
```

with, above it, `val layout = settings.layout` and `val message = (ui.blocked?.let(::blockedMessage) ?: ui.notice)?.let { it to (ui.blocked != null) }`. `UNDER_THE_PAD` goes; `WithPreview` takes `under: Dp` in its place, given `layout.under(layout.visible).dp`.

In `KeysTab`:

```kotlin
    val context = LocalContext.current
    val prefs = remember { TouchpadPrefs(context) }
    var pad by remember { mutableStateOf(prefs.read()) }
```

and `settings = pad` for `KeysScreen`.

- [ ] **Step 5: Pictures.** In `ScreenshotTest`:

```kotlin
    private val mine = PadSettings(
        PadLayout(
            listOf(PadRow.Keys, PadRow.Pad, PadRow.Keyboard, PadRow.Clicks, PadRow.Modifiers),
            hidden = setOf(PadRow.Modifiers), padHeight = 400, strip = Strip.Left,
        ),
    )

    @Test
    fun keys_rearranged() {
        show { WithBar(Tab.Keys) { KeysScreen(KeysUi("My-PC", enabled = true, modifiers = true), {}, settings = mine) } }
        shot("keys-rearranged")
    }

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun keys_rearranged_lying_down() {
        show { KeysScreen(KeysUi("My-PC", enabled = true, modifiers = true), {}, settings = mine) }
        shot("keys-rearranged-land")
    }
```

- [ ] **Step 6:** Before the change, copy the pictures `keys*.png` of task 0 to a scratch folder. PHONE KeysLayoutTest, KeysScreenTest, RoughEdgesTest, BottomBarTest, ScreenshotTest. Expected: all pass, the old tests unchanged. The old `keys*.png` are the same as before; only `keys-typing` and `keys-preview-typing` may differ by the 2 dp between the toggles and the keys, which is now 8 there too.

- [ ] **Step 7:** Commit: `git commit -m "Phone: Keys & mouse is drawn from a layout"`.

---

### Task 5: Touchpad settings

**Files:**
- Create: `K/ui/keys/TouchpadPanel.kt`, `T/TouchpadPanelTest.kt`
- Modify: `K/ui/keys/KeysScreen.kt`, `K/ui/keys/KeysTab.kt`, `T/ScreenshotTest.kt`

**Interfaces:**
- Consumes: tasks 2 to 4.
- Produces:
  - `KeysUi.oldForSmooth: Boolean = false` (the PC is there and cannot smooth)
  - `class TuneActions(val toggle: () -> Unit = {}, val change: (PadSettings) -> Unit = {}, val arrange: () -> Unit = {})`
  - `KeysScreen(…, tuning: Boolean = false, tune: TuneActions = TuneActions())`
  - `fun sensitivityAt(part: Float): Int`

- [ ] **Step 1: Write the failing tests**, `TouchpadPanelTest.kt` (same rule, theme and `@Config` as `KeysLayoutTest`):

```kotlin
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class TouchpadPanelTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val sent = mutableListOf<InputEvent>()
    private var ui by mutableStateOf(KeysUi("My-PC", enabled = true, modifiers = true))
    private var settings by mutableStateOf(PadSettings())
    private var tuning by mutableStateOf(true)
    private var arranged = 0

    private fun show() {
        compose.setContent {
            TetherTheme(dark = true) {
                KeysScreen(
                    ui, { sent += it }, settings = settings, tuning = tuning,
                    tune = TuneActions({ tuning = !tuning }, { settings = it }, { arranged++ }),
                )
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun the_header_button_opens_and_closes_it() {
        tuning = false
        show()
        compose.onNodeWithText("Smooth pointer").assertDoesNotExist()
        compose.onNodeWithContentDescription("Touchpad settings").performClick()
        compose.onNodeWithText("Smooth pointer").assertExists()
        compose.onNodeWithContentDescription("Touchpad settings").performClick()
        compose.onNodeWithText("Smooth pointer").assertDoesNotExist()
    }

    @Test
    fun only_the_touch_area_is_above_it_and_it_works() {
        settings = PadSettings(PadLayout(PadRow.entries.reversed()))
        show()
        compose.onNodeWithText("Show keyboard").assertDoesNotExist()
        compose.onNodeWithText("Changes work at once. Try them on the touch area above.").assertExists()
        compose.onNodeWithTag("touchpad").performTouchInput {
            down(Offset(60f, 60f))
            repeat(5) { moveBy(Offset(20f, 0f)) }
            up()
        }
        compose.waitForIdle()
        assertTrue(sent.isNotEmpty() && sent.all { it is InputEvent.Move })
    }

    @Test
    fun the_slider_goes_in_tens_from_50_to_200() {
        assertEquals(listOf(50, 50, 100, 130, 200, 200), listOf(-1f, 0f, 1 / 3f, 0.52f, 1f, 9f).map(::sensitivityAt))
        show()
        compose.onNodeWithTag("sensitivity").performTouchInput { down(center); moveTo(centerRight); up() }
        compose.waitForIdle()
        assertEquals(200, settings.sensitivity)
        compose.onNodeWithTag("sensitivity").performSemanticsAction(SemanticsActions.SetProgress) { it(80f) }
        compose.waitForIdle()
        assertEquals(80, settings.sensitivity)
        compose.onNodeWithText("80%").assertExists()
    }

    @Test
    fun smoothing_is_a_switch_and_an_older_pc_says_why_not() {
        show()
        compose.onNodeWithText("Smooth pointer").assertIsOff().performClick()
        compose.waitForIdle()
        assertTrue(settings.smooth)
        ui = ui.copy(oldForSmooth = true)
        compose.onNodeWithText("Smooth pointer").assertIsOff().assertIsNotEnabled()
        compose.onNodeWithText("Update Tether on the PC to use this.").assertExists()
        assertTrue("the choice is kept", settings.smooth)
    }

    @Test
    fun without_the_pc_it_says_so_and_still_takes_choices() {
        ui = ui.copy(enabled = false)
        show()
        compose.onNodeWithText("Connect to your PC to try changes here.").assertExists()
        compose.onNodeWithText("Smooth pointer").performClick()
        compose.waitForIdle()
        assertTrue(settings.smooth)
    }

    @Test
    fun back_and_a_pull_down_close_it_and_arrange_opens() {
        show()
        compose.onNodeWithText("Arrange buttons").performClick()
        assertEquals(1, arranged)
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        assertFalse(tuning)
        tuning = true
        compose.waitForIdle()
        compose.onNodeWithTag("panel handle").performTouchInput { swipeDown(centerY, centerY + 200.dp.toPx()) }
        compose.waitForIdle()
        assertFalse(tuning)
    }

    @Test
    @Config(qualifiers = "w823dp-h384dp-land-xhdpi")
    fun lying_down_it_stands_where_the_buttons_were() {
        show()
        val panel = compose.onNodeWithTag("touchpad panel").getUnclippedBoundsInRoot()
        assertTrue(panel.left > compose.onNodeWithTag("touchpad").getUnclippedBoundsInRoot().right)
    }

    @Test
    fun every_control_is_there_with_very_large_text() {
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) {
                TetherTheme(dark = true) { KeysScreen(ui, {}, tuning = true) }
            }
        }
        compose.onNodeWithText("Arrange buttons").performScrollTo().assertIsDisplayed()
        val pad = compose.onNodeWithTag("touchpad").getUnclippedBoundsInRoot()
        assertTrue((pad.bottom - pad.top).value >= 150)
    }
}
```

- [ ] **Step 2:** PHONE TouchpadPanelTest. Expected: does not compile.

- [ ] **Step 3: Write `TouchpadPanel.kt`:**

```kotlin
/** What Touchpad settings asks for. */
class TuneActions(
    val toggle: () -> Unit = {},
    val change: (PadSettings) -> Unit = {},
    val arrange: () -> Unit = {},
)

private const val LEAST = 50
private const val MOST = 200

/** The sensitivity in percent at a [part] of the slider, in steps of ten. */
fun sensitivityAt(part: Float): Int = LEAST + (part.coerceIn(0f, 1f) * (MOST - LEAST) / 10).roundToInt() * 10

/** Not a sheet: the touch area beside it keeps working, so a change is felt at once. */
@Composable
internal fun TouchpadPanel(ui: KeysUi, settings: PadSettings, tune: TuneActions, modifier: Modifier) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(22.dp)
    Column(
        modifier
            .clip(shape)
            .background(colors.card)
            .border(1.dp, colors.line, shape)
            .testTag("touchpad panel"),
    ) {
        PullToClose(tune.toggle)
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
        ) {
            Label("Touchpad settings", inter(17f, 750))
            Label(
                if (ui.enabled) "Changes work at once. Try them on the touch area above."
                else "Connect to your PC to try changes here.",
                inter(12f, 450, 1.4f), Modifier.padding(top = 2.dp, bottom = 14.dp), colors.muted,
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label("Sensitivity", inter(14f, 650), Modifier.weight(1f))
                Label("${settings.sensitivity}%", inter(14f, 700), color = colors.muted)
            }
            SensitivitySlider(settings.sensitivity) { tune.change(settings.copy(sensitivity = it)) }
            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                Label("Slower, more exact", inter(12f, 450), color = colors.muted)
                Label("Faster", inter(12f, 450), color = colors.muted)
            }
            SmoothRow(settings.smooth && !ui.oldForSmooth, !ui.oldForSmooth) { tune.change(settings.copy(smooth = it)) }
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .clickable(role = Role.Button, onClick = tune.arrange)
                    .heightIn(min = 56.dp)
                    .padding(vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Label("Arrange buttons", inter(14f, 650))
                    Label(
                        "Move, resize or hide the touch area and buttons.",
                        inter(12f, 450, 1.35f), Modifier.padding(top = 2.dp), colors.muted,
                    )
                }
                Glyph(R.drawable.ic_chevron, 20.dp, colors.muted)
            }
        }
    }
}

@Composable
private fun SmoothRow(on: Boolean, can: Boolean, change: (Boolean) -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .padding(top = 8.dp)
            .toggleable(on, enabled = can, role = Role.Switch, onValueChange = change)
            .heightIn(min = 56.dp)
            .padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Label("Smooth pointer", inter(14f, 650), color = if (can) colors.text else colors.muted)
            Label(
                if (can) "Evens out jumps on a slow connection. The pointer follows a moment later."
                else "Update Tether on the PC to use this.",
                inter(12f, 450, 1.35f), Modifier.padding(top = 2.dp), colors.muted,
            )
        }
        SwitchKnob(on)
    }
}

@Composable
private fun PullToClose(close: () -> Unit) {
    var pulled by remember { mutableFloatStateOf(0f) }
    val enough = with(LocalDensity.current) { 48.dp.toPx() }
    Box(
        Modifier
            .fillMaxWidth()
            .height(28.dp)
            .testTag("panel handle")
            .draggable(
                rememberDraggableState { pulled += it }, Orientation.Vertical,
                onDragStarted = { pulled = 0f },
                onDragStopped = { if (pulled > enough) close() },
            ),
        Alignment.Center,
    ) { Box(Modifier.size(36.dp, 4.dp).clip(CircleShape).background(LocalColors.current.line)) }
}

@Composable
private fun SensitivitySlider(percent: Int, onChange: (Int) -> Unit) {
    val colors = LocalColors.current
    val now by rememberUpdatedState(percent)
    val change by rememberUpdatedState(onChange)
    fun set(part: Float) = sensitivityAt(part).let { if (it != now) change(it) }
    fun part(of: Int) = (of - LEAST) / (MOST - LEAST).toFloat()
    BoxWithConstraints(
        Modifier
            .fillMaxWidth()
            .height(48.dp)
            .testTag("sensitivity")
            .semantics {
                contentDescription = "Sensitivity"
                stateDescription = "$percent percent"
                progressBarRangeInfo =
                    ProgressBarRangeInfo(percent.toFloat(), LEAST.toFloat()..MOST.toFloat(), (MOST - LEAST) / 10 - 1)
                setProgress {
                    set(part(it.roundToInt()))
                    true
                }
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    var finger = awaitFirstDown()
                    while (true) {
                        finger.consume()
                        set(finger.position.x / size.width)
                        if (!finger.pressed) break
                        finger = awaitPointerEvent().changes.firstOrNull { it.id == finger.id } ?: break
                    }
                }
            },
        Alignment.CenterStart,
    ) {
        Box(Modifier.fillMaxWidth().height(8.dp).clip(CircleShape).background(colors.raise)) {
            Box(Modifier.fillMaxWidth(part(percent)).fillMaxHeight().background(colors.accent))
        }
        // Where it starts: today's speed.
        Box(Modifier.offset(x = maxWidth * part(100) - 1.dp).size(2.dp, 18.dp).background(colors.muted))
        Box(
            Modifier
                .offset(x = (maxWidth - 20.dp) * part(percent))
                .size(20.dp)
                .shadow(3.dp, CircleShape)
                .background(Color.White, CircleShape),
        )
    }
}
```

`res/drawable/ic_chevron.xml` is `ic_tune.xml` with `android:pathData="M9 6l6 6-6 6"`.

- [ ] **Step 4: Put it on the screen.** `KeysUi` gets `/** The PC is there and too old to smooth the pointer. */ val oldForSmooth: Boolean = false`. `HeaderRow` ends with the tune button, 40 dp like the screen's button beside it:

```kotlin
        Box(
            Modifier
                .size(40.dp)
                .clip(RoundedCornerShape(12.dp))
                .background(if (tuning) colors.accent else colors.card)
                .toggleable(value = tuning, role = Role.Button) { toggleTuning() }
                .semantics { contentDescription = "Touchpad settings" },
            Alignment.Center,
        ) { Glyph(R.drawable.ic_tune, 20.dp, if (tuning) colors.onAccent else colors.text) }
```

`Header` always uses `TextUpTo` now, as there is always a button. In `KeysScreen`, `BackHandler(tuning) { tune.toggle() }` and `LaunchedEffect(tuning) { if (tuning) field.hide() }`. What follows `Header` becomes a `when`: `tuning -> Tuning(…)`, then `ui.needsUpdate -> Tile(…)` (without its `return@Column`), else today's `WithPreview`.

```kotlin
/** The touch area alone, and the settings under it, or beside it when the phone lies down. */
@Composable
private fun Tuning(
    ui: KeysUi, settings: PadSettings, tune: TuneActions, upright: Boolean, modifier: Modifier,
    pad: @Composable () -> Unit,
) = BoxWithConstraints(modifier) {
    val shade = Modifier.alpha(if (ui.enabled) 1f else FADED)
    if (upright) {
        val most = (maxHeight - PadLayout.LEAST_HEIGHT.dp - 10.dp).coerceAtLeast(120.dp)
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(Modifier.weight(1f).fillMaxWidth().then(shade)) { pad() }
            TouchpadPanel(ui, settings, tune, Modifier.fillMaxWidth().heightIn(max = most))
        }
    } else {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(Modifier.weight(1f).fillMaxHeight().then(shade)) { pad() }
            TouchpadPanel(ui, settings, tune, Modifier.width(320.dp).fillMaxHeight())
        }
    }
}
```

In `KeysTab`:

```kotlin
    var tuning by rememberSaveable { mutableStateOf(false) }
    val canSmooth = state?.smooth == true
    SideEffect { session?.smooth = pad.smooth && canSmooth }
    val feel = TouchFeel(
        pad.sensitivity / 100f, session?.zoom?.takeIf { state?.modifiers == true }, state?.middle == true,
    )
```

`oldForSmooth = online && !canSmooth`, `tuning = tuning`, and `TuneActions(toggle = { tuning = !tuning }, change = { pad = it; prefs.save(it) })`.

- [ ] **Step 5: Pictures.** In `ScreenshotTest`: `keys-tuning` (412 by 915, dark and, with `dark = false`, light as the file does for others), `keys-tuning-large` (text 2), `keys-tuning-land` (`w824dp-h384dp-land`), `keys-tuning-old-pc` (`oldForSmooth = true`), each

```kotlin
        show { WithBar(Tab.Keys) { KeysScreen(previewing, {}, tuning = true, preview = { pane() }) } }
```

- [ ] **Step 6:** PHONE TouchpadPanelTest, KeysScreenTest, KeysLayoutTest, RoughEdgesTest, ScreenshotTest. Expected: all pass. Compare the pictures with `design/touchpad/board.png`. Commit: `git commit -m "Phone: Touchpad settings with sensitivity and smooth pointer"`.

---

### Task 6: Arrange

**Files:**
- Create: `K/ui/keys/ArrangeScreen.kt`, `res/drawable/{ic_grip,ic_eye_off,ic_resize}.xml`, `T/ArrangeTest.kt`
- Modify: `K/ui/keys/PadLayout.kt`, `K/ui/keys/KeysTab.kt`, `K/ui/AppRoot.kt`, `T/BottomBarTest.kt`, `T/ScreenshotTest.kt`

**Interfaces:**
- Consumes: `PadLayout` (`moved`, `most`, `encode`, `decode`), `TuneActions.arrange`, `Modifier.dots`.
- Produces: `fun landing(order: List<PadRow>, row: PadRow, by: Float, gap: Float, height: (PadRow) -> Float): Int`; `ArrangeScreen(saved: PadLayout, room: Float, done: (PadLayout) -> Unit, cancel: () -> Unit, modifier: Modifier = Modifier)`; `KeysTab(…, arranging: Boolean = false, arrange: (Boolean) -> Unit = {})`.

- [ ] **Step 1: Write the failing tests.** In `PadLayoutTest`:

```kotlin
    @Test
    fun a_dragged_row_lands_past_the_middle_of_its_neighbour_however_high_it_is_itself() {
        val high = { row: PadRow -> if (row == Pad) 330f else 56f }
        fun to(row: PadRow, by: Float) = landing(PadRow.entries, row, by, 10f, high)
        assertEquals(0, to(Pad, 0f))
        assertEquals(0, to(Pad, 27f))
        assertEquals(1, to(Pad, 29f))
        assertEquals(4, to(Pad, 900f))
        assertEquals(1, to(Clicks, -170f))
        assertEquals(0, to(Clicks, -176f))
        assertEquals(4, to(Keyboard, 50f))
    }
```

`ArrangeTest.kt` (rule, theme and `@Config` as in `KeysLayoutTest`):

```kotlin
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class ArrangeTest {
    @get:Rule val compose = createComposeRule()
    private var saved: PadLayout? = null
    private var cancelled = 0

    private val screen = @Composable {
        TetherTheme(dark = true) { ArrangeScreen(PadLayout(), 700f, { saved = it }, { cancelled++ }) }
    }

    private fun done(): PadLayout {
        compose.onNodeWithText("Done").performClick()
        return saved!!
    }

    private fun act(row: PadRow, label: String) {
        val actions = compose.onNodeWithTag("row ${row.id}").fetchSemanticsNode()
            .config[SemanticsActions.CustomActions]
        compose.runOnUiThread { actions.single { it.label == label }.action() }
        compose.waitForIdle()
    }

    private fun drag(tag: String, by: Dp) {
        compose.onNodeWithTag(tag).performScrollTo().performTouchInput {
            down(center)
            repeat(10) { moveBy(Offset(0f, by.toPx() / 10)) }
            up()
        }
        compose.waitForIdle()
    }

    @Test
    fun a_row_is_dragged_to_another_place() {
        compose.setContent(screen)
        drag("grip modifiers", (-80).dp)
        assertEquals(listOf(Pad, Modifiers, Clicks, Keys, Keyboard), done().order)
    }

    @Test
    fun a_row_is_hidden_and_shown_and_the_area_has_no_eye() {
        compose.setContent(screen)
        compose.onNodeWithContentDescription("Hide ${Keys.label}").performClick()
        compose.onNodeWithContentDescription("Show ${Keys.label}").assertExists()
        compose.onNodeWithContentDescription("Hide ${Pad.label}").assertDoesNotExist()
        assertEquals(setOf(Keys), done().hidden)
    }

    @Test
    fun the_area_is_pulled_bigger_and_smaller_within_its_limits() {
        compose.setContent(screen)
        drag("resize", 60.dp)
        // Less what the finger moves before it counts as a drag.
        assertTrue("${done().padHeight}", done().padHeight!! in 370..392)
        drag("resize", 600.dp)
        assertEquals(454, done().padHeight)
        repeat(3) { drag("resize", (-200).dp) }
        assertEquals(160, done().padHeight)
    }

    @Test
    fun the_strip_goes_left_right_or_away() {
        compose.setContent(screen)
        compose.onNodeWithText("Left").performClick()
        assertEquals(Strip.Left, done().strip)
        compose.onNodeWithText("Off").performClick()
        assertEquals(Strip.Off, done().strip)
    }

    @Test
    fun everything_goes_back_and_cancel_keeps_nothing() {
        compose.setContent(screen)
        act(Pad, "Move down")
        compose.onNodeWithText("Put everything back").performScrollTo().performClick()
        assertEquals(PadLayout(), done())
        saved = null
        compose.onNodeWithText("Cancel").performClick()
        assertEquals(1, cancelled)
        assertNull(saved)
    }

    @Test
    fun a_screen_reader_can_do_all_of_it() {
        compose.setContent(screen)
        act(Keyboard, "Move up")
        act(Clicks, "Hide")
        act(Pad, "Bigger")
        val now = done()
        assertEquals(listOf(Pad, Clicks, Modifiers, Keyboard, Keys), now.order)
        assertEquals(setOf(Clicks), now.hidden)
        assertEquals(350, now.padHeight)
        act(Clicks, "Show")
        act(Pad, "Smaller")
        assertEquals(330 to emptySet<PadRow>(), done().let { it.padHeight to it.hidden })
    }

    @Test
    fun turning_the_phone_keeps_the_draft() {
        val turning = StateRestorationTester(compose)
        turning.setContent(screen)
        act(Pad, "Move down")
        turning.emulateSavedInstanceStateRestore()
        assertEquals(listOf(Clicks, Pad, Modifiers, Keys, Keyboard), done().order)
    }

    @Test
    fun every_handle_can_be_touched_on_48_dp() {
        compose.setContent(screen)
        (PadRow.entries.map { "grip ${it.id}" } + "resize").forEach {
            val at = compose.onNodeWithTag(it).getUnclippedBoundsInRoot()
            assertTrue(it, (at.right - at.left).value >= 48 && (at.bottom - at.top).value >= 48)
        }
    }

    @Test
    @Config(qualifiers = "w823dp-h384dp-land-xhdpi")
    fun lying_down_it_scrolls_and_does_not_shrink_the_area() {
        compose.setContent(screen)
        compose.onNodeWithText("Put everything back").performScrollTo().assertIsDisplayed()
        assertEquals(PadLayout(), done())
    }
}
```

In `BottomBarTest`, beside `with_the_keyboard_up_…`, with the same set-up: open "Keys & mouse", tap "Touchpad settings" and "Arrange buttons"; `bottom bar` and `touchpad` do not exist and "Done" does; Back; "Arrange buttons" is there again and so is the bar; open Arrange again, tap "Done": the bar is there.

- [ ] **Step 2:** PHONE ArrangeTest, PadLayoutTest, BottomBarTest. Expected: does not compile.

- [ ] **Step 3: `landing`** in `PadLayout.kt`:

```kotlin
/**
 * The place where [row] lands when it is let go [by] below (or above) where it was. It
 * changes places with a neighbour once its upper edge has passed that one's middle, so a
 * high row need not be dragged further than a low one.
 */
fun landing(order: List<PadRow>, row: PadRow, by: Float, gap: Float, height: (PadRow) -> Float): Int {
    val top = order.takeWhile { it != row }.fold(0f) { sum, each -> sum + height(each) + gap } + by
    var at = 0f
    return (order - row).count { other ->
        val middle = at + height(other) / 2
        at += height(other) + gap
        middle < top
    }
}
```

- [ ] **Step 4: Write `ArrangeScreen.kt`.** The icons are copies of `ic_tune.xml` with these paths: `ic_grip` `M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01` (stroke 3.2), `ic_eye_off` `M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12zM4 20 20 4`, `ic_resize` `M8 9l4-4 4 4M8 15l4 4 4-4`.

```kotlin
private const val GAP = 10f
private const val STEP = 20

private val DraftSaver = listSaver<PadLayout, String>({ it.encode() }, { PadLayout.decode(it) })

/** The rows of "Keys & mouse" to be moved, resized and hidden. Nothing here reaches the PC. */
@Composable
fun ArrangeScreen(
    saved: PadLayout,
    /** What the rows have on "Keys & mouse" with the phone upright, in dp. */
    room: Float,
    done: (PadLayout) -> Unit,
    cancel: () -> Unit,
    modifier: Modifier = Modifier,
) {
    BackHandler(onBack = cancel)
    val colors = LocalColors.current
    val density = LocalDensity.current.density
    val haptic = LocalHapticFeedback.current
    var draft by rememberSaveable(stateSaver = DraftSaver) { mutableStateOf(saved) }
    var lifted by remember { mutableStateOf<PadRow?>(null) }
    /** How far the lifted row is from its place, in dp. */
    var by by remember { mutableFloatStateOf(0f) }
    val scroll = rememberScrollState()

    val padHeight = draft.padHeight ?: PadLayout.DEFAULT_HEIGHT
    fun height(row: PadRow) = if (row == PadRow.Pad) padHeight.toFloat() else row.height
    fun resize(to: Int) {
        // A saved height above what there is room for now can be pulled down, not further up.
        val most = maxOf(draft.most(room), minOf(padHeight, to))
        draft = draft.copy(padHeight = to.coerceIn(PadLayout.LEAST_HEIGHT, most))
    }
    val place = lifted?.let { landing(draft.order, it, by, GAP, ::height) }
    LaunchedEffect(lifted, place) { if (lifted != null) haptic.performHapticFeedback(HapticFeedbackType.LongPress) }
    fun drop() {
        val row = lifted ?: return
        draft = draft.moved(row, landing(draft.order, row, by, GAP, ::height) - draft.order.indexOf(row))
        lifted = null
        by = 0f
    }

    Column(modifier.fillMaxSize().padding(start = 14.dp, end = 14.dp, top = 6.dp, bottom = 8.dp)) {
        TextUpTo {
            Row(
                Modifier.fillMaxWidth().padding(start = 4.dp, top = 8.dp, bottom = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Label("Arrange", inter(22f, 750), Modifier.weight(1f), lines = 1)
                Button(cancel, Modifier.heightIn(min = 48.dp)) { Label("Cancel", inter(14f, 700), lines = 1) }
                Button({ done(draft) }, Modifier.heightIn(min = 48.dp), kind = ButtonKind.Primary) {
                    Label("Done", inter(14f, 800), lines = 1)
                }
            }
        }
        BoxWithConstraints(Modifier.weight(1f)) {
            val view = maxHeight.value
            // The order as it would be if the row were let go now.
            val order = lifted?.let { draft.moved(it, place!! - draft.order.indexOf(it)).order } ?: draft.order
            fun top(row: PadRow, of: List<PadRow>) =
                of.takeWhile { it != row }.fold(0f) { sum, each -> sum + height(each) + GAP }

            // Near an edge the list goes on by itself, and the lifted row with it.
            LaunchedEffect(lifted) {
                val row = lifted ?: return@LaunchedEffect
                while (true) {
                    withFrameNanos {}
                    val at = top(row, draft.order) + by - scroll.value / density
                    val pull = when {
                        at < 0f && by < 0f -> -8f
                        at + minOf(height(row), 56f) > view && by > 0f -> 8f
                        else -> 0f
                    }
                    if (pull != 0f) by += scroll.scrollBy(pull * density) / density
                }
            }
            Column(Modifier.verticalScroll(scroll, enabled = lifted == null)) {
                Box(Modifier.fillMaxWidth().height((order.fold(0f) { sum, each -> sum + height(each) + GAP }).dp)) {
                    lifted?.let {
                        Box(
                            Modifier
                                .offset(y = top(it, order).dp)
                                .fillMaxWidth()
                                .height(height(it).dp)
                                .dashedBorder(colors.accent, 16.dp, 2.dp),
                        )
                    }
                    PadRow.entries.forEach { row ->
                        val held = row == lifted
                        val rest by animateFloatAsState(top(row, order), label = "row")
                        ArrangeRow(
                            row, draft, padHeight,
                            Modifier
                                .zIndex(if (held) 1f else 0f)
                                .offset { IntOffset(0, ((if (held) top(row, draft.order) + by else rest) * density).roundToInt()) }
                                .fillMaxWidth()
                                .height(height(row).dp),
                            held,
                            lift = { lifted = row; by = 0f },
                            drag = { by += it / density },
                            drop = ::drop,
                            move = { draft = draft.moved(row, it) },
                            hide = { hidden -> draft = draft.copy(hidden = if (hidden) draft.hidden + row else draft.hidden - row) },
                            strip = { draft = draft.copy(strip = it) },
                            resize = ::resize,
                        )
                    }
                }
                Button(
                    { draft = PadLayout() }, Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) { Label("Put everything back", inter(14f, 700)) }
            }
        }
    }
}

@Composable
private fun ArrangeRow(
    row: PadRow, draft: PadLayout, padHeight: Int, modifier: Modifier, held: Boolean,
    lift: () -> Unit, drag: (Float) -> Unit, drop: () -> Unit,
    move: (Int) -> Unit, hide: (Boolean) -> Unit, strip: (Strip) -> Unit, resize: (Int) -> Unit,
) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(16.dp)
    val hidden = row in draft.hidden
    val isPad = row == PadRow.Pad
    val height by rememberUpdatedState(padHeight)
    val setHeight by rememberUpdatedState(resize)
    val currentDrop by rememberUpdatedState(drop)
    fun action(label: String, run: () -> Unit) = CustomAccessibilityAction(label) { run(); true }
    val actions = buildList {
        if (draft.order.first() != row) add(action("Move up") { move(-1) })
        if (draft.order.last() != row) add(action("Move down") { move(1) })
        if (isPad) {
            add(action("Bigger") { resize(height + STEP) })
            add(action("Smaller") { resize(height - STEP) })
        } else {
            add(if (hidden) action("Show") { hide(false) } else action("Hide") { hide(true) })
        }
    }
    Box(
        modifier
            .shadow(if (held) 8.dp else 0.dp, shape)
            .clip(shape)
            .background(colors.card)
            .then(if (isPad) Modifier.dots(colors) else Modifier)
            .border(1.dp, if (held) colors.accent else colors.line, shape)
            .testTag("row ${row.id}")
            .semantics {
                contentDescription = row.label
                stateDescription = if (hidden) "Hidden" else "Shown"
                customActions = actions
            },
    ) {
        Row(Modifier.fillMaxWidth().then(if (isPad) Modifier else Modifier.fillMaxHeight()), verticalAlignment = Alignment.CenterVertically) {
            Box(
                Modifier
                    // Taller than a low row: the touch still counts beside it.
                    .size(48.dp).requiredHeight(48.dp)
                    .testTag("grip ${row.id}")
                    .pointerInput(row) {
                        detectDragGestures(
                            onDragStart = { lift() }, onDragEnd = { currentDrop() }, onDragCancel = { currentDrop() },
                        ) { change, amount ->
                            change.consume()
                            drag(amount.y)
                        }
                    },
                Alignment.Center,
            ) { Glyph(R.drawable.ic_grip, 22.dp, colors.muted) }
            Box(Modifier.weight(1f).alpha(if (hidden) 0.42f else 1f)) {
                TextUpTo { Label(row.label, inter(14f, 650), lines = 1) }
            }
            if (!isPad) {
                Box(
                    Modifier
                        .size(48.dp)
                        .clickable(role = Role.Button) { hide(!hidden) }
                        .semantics { contentDescription = "${if (hidden) "Show" else "Hide"} ${row.label}" },
                    Alignment.Center,
                ) {
                    Glyph(
                        if (hidden) R.drawable.ic_eye_off else R.drawable.ic_eye, 22.dp,
                        if (hidden) colors.muted else colors.text,
                    )
                }
            }
        }
        if (isPad) {
            Column(Modifier.align(Alignment.Center).width(240.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Label("Scroll strip", inter(12.5f, 650), Modifier.padding(bottom = 6.dp), colors.muted)
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
                    Strip.entries.forEach {
                        Choice(draft.strip == it, { strip(it) }, Modifier.weight(1f).heightIn(min = 48.dp)) {
                            TextUpTo { Label(it.name, inter(13f, 700), lines = 1) }
                        }
                    }
                }
            }
            Row(
                Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .height(48.dp)
                    .testTag("resize")
                    .pointerInput(Unit) {
                        var to = 0f
                        detectVerticalDragGestures(onDragStart = { to = height.toFloat() }) { change, amount ->
                            change.consume()
                            to += amount / density
                            setHeight(to.roundToInt())
                        }
                    },
                Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
                Alignment.CenterVertically,
            ) {
                Glyph(R.drawable.ic_resize, 18.dp, colors.accent)
                TextUpTo { Label("Pull to resize", inter(12.5f, 650), color = colors.accent, lines = 1) }
            }
        }
    }
}
```

- [ ] **Step 5: Show it.** `AppRoot`: `var arranging by rememberSaveable { mutableStateOf(false) }`, `val bare = typing || arranging && screen == Screen.Keys`; `underBar` uses `!bare` in place of `!typing`, `bar = !bare`; `KeysTab(…, arranging = arranging, arrange = { arranging = it })`. In `KeysTab`:

```kotlin
    // Leaving the tab drops the draft.
    val leave by rememberUpdatedState(arrange)
    DisposableEffect(Unit) { onDispose { leave(false) } }
    LaunchedEffect(arranging, session) { if (arranging) session?.releaseAll() }
    if (arranging) {
        ArrangeScreen(
            pad.layout, uprightRoom(),
            done = {
                pad = pad.copy(layout = it)
                prefs.save(pad)
                arrange(false)
            },
            cancel = { arrange(false) },
            modifier = modifier,
        )
        return
    }
```

placed after every `remember` and effect, right before `KeysScreen(…)`, with `arrange = { arrange(true) }` in `TuneActions` and

```kotlin
/** What the rows of "Keys & mouse" have when the phone is upright and nothing else is shown, in dp. */
@Composable
private fun uprightRoom(): Float {
    val screen = LocalConfiguration.current
    val bars = with(LocalDensity.current) {
        (WindowInsets.systemBars.getTop(this) + WindowInsets.systemBars.getBottom(this)).toDp().value
    }
    return maxOf(screen.screenHeightDp, screen.screenWidthDp) - bars - AROUND_THE_ROWS
}

/** The header, the page's own edges and the bottom bar. */
private const val AROUND_THE_ROWS = 156f
```

A test in `BottomBarTest` compares it with the real page: with the default layout and `padHeight = 2_000`, the touch area drawn on "Keys & mouse" is within 6 dp of `PadLayout().most(uprightRoom())`; correct the constant if it is not.

- [ ] **Step 6: Pictures.** `ScreenshotTest`: `arrange` (default), `arrange-changed` (layout `mine` of task 4), `arrange-large` (text 2), `arrange-land`, and `arrange` in light, all through `ArrangeScreen(…, room = 613f, {}, {})`. To see a lifted row, `arrange-dragging`: `performTouchInput { down(center); moveBy(Offset(0f, 90.dp.toPx())) }` on `grip clicks`, then `shot`.

- [ ] **Step 7:** PHONE ArrangeTest, PadLayoutTest, BottomBarTest, ScreenshotTest. Expected: all pass. Compare with `design/touchpad/board.png`. Commit: `git commit -m "Phone: move, resize and hide the rows of Keys & mouse"`.

---

### Task 7: The preview's row and the choice of a screen

**Files:**
- Create: `K/ui/screen/ScreenPicker.kt`, `T/ScreenPickerTest.kt`
- Modify: `K/ui/screen/ScreenPane.kt`, `K/ui/screen/ScreenPreview.kt`, `K/ui/keys/KeysTab.kt` (two lines), `T/ScreenPreviewTest.kt`, `T/ScreenshotTest.kt`

**Interfaces:**
- Consumes: task 2.
- Produces:
  - `data class ScreenBox(val screen: PcScreen, val x: Float, val y: Float, val width: Float, val height: Float)`, `fun place(screens: List<PcScreen>, width: Float, tallest: Float): List<ScreenBox>` (dp)
  - `ScreenPickerSheet(screens, shown: Int?, pick: (Int) -> Unit, onDismiss)` and its content `ScreenPicker(screens, shown, pick)`
  - `ScreenPane(…, pick: () -> Unit = {})`
  - `PreviewSettings(quality, metered, onQuality, scale = null, run = {})` and the same for the sheet
  - `ScreenPreview(…, chosen: Int? = null, choose: (Int) -> Unit = {})`

- [ ] **Step 1: Write the failing tests**, `ScreenPickerTest.kt`:

```kotlin
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class ScreenPickerTest {
    @get:Rule val compose = createComposeRule()

    private fun pc(id: Int, x: Int, y: Int, w: Int = 1920, h: Int = 1080) = PcScreen(id, "Screen ${id + 1}", id == 0, x, y, w, h)

    private fun check(boxes: List<ScreenBox>, width: Float = 340f) {
        boxes.forEach {
            assertTrue("$it", it.width >= 47.9f && it.height >= 47.9f)
            assertTrue("$it", it.x >= -0.1f && it.x + it.width <= width + 0.1f && it.y >= -0.1f)
        }
        for (a in boxes) for (b in boxes) if (a !== b) {
            val apart = a.x + a.width <= b.x + 0.1f || b.x + b.width <= a.x + 0.1f ||
                a.y + a.height <= b.y + 0.1f || b.y + b.height <= a.y + 0.1f
            assertTrue("$a over $b", apart)
        }
    }

    @Test
    fun they_stand_as_windows_has_them_and_to_scale() {
        val (main, second) = place(listOf(pc(0, 0, 0, 2560, 1440), pc(1, -1920, 0)), 340f, 200f).also(::check)
        assertEquals(0f, second.x, 0.1f)
        assertEquals(second.width, main.x, 0.1f)
        assertEquals(2560f / 1920, main.width / second.width, 0.01f)
        assertEquals(16f / 9, main.width / main.height, 0.01f)
        val (upper, lower) = place(listOf(pc(0, 0, 0), pc(1, 0, 1080)), 340f, 200f).also(::check)
        assertEquals(upper.height, lower.y, 0.1f)
        assertEquals(200f, lower.y + lower.height, 0.1f)
    }

    @Test
    fun very_uneven_ones_can_still_be_touched() {
        check(place(listOf(pc(0, 0, 0, 7680, 2160), pc(1, 7680, 0, 800, 480)), 340f, 200f))
        check(place((0..5).map { pc(it, it * 1920, 0) }, 340f, 200f))
        check(place(listOf(pc(0, 0, 0, 5120, 1440), pc(1, 5120, 0, 1080, 1920), pc(2, 0, 1440, 640, 480)), 340f, 200f))
    }

    @Test
    fun without_sizes_or_places_they_are_equal_and_in_a_row() {
        for (screens in listOf((0..2).map { pc(it, 0, 0, 0, 0) }, (0..2).map { pc(it, 0, 0) })) {
            val boxes = place(screens, 340f, 200f).also(::check)
            assertEquals(1, boxes.map { it.width to it.y }.distinct().size)
            assertEquals(listOf(0, 1, 2), boxes.sortedBy { it.x }.map { it.screen.id })
        }
    }

    @Test
    fun a_tap_shows_that_screen_and_the_one_shown_is_marked() {
        val picked = mutableListOf<Int>()
        compose.setContent {
            TetherTheme(dark = true) { Column { ScreenPicker(listOf(pc(0, 0, 0), pc(1, 1920, 0)), 0) { picked += it } } }
        }
        compose.onNodeWithText("Screen 1", substring = true).assertIsSelected()
        compose.onNodeWithText("Screen 2", substring = true).assertIsNotSelected().performClick()
        assertEquals(listOf(1), picked)
    }
}
```

In `ScreenPreviewTest`:

```kotlin
    private fun pane(count: Int, scale: ScreenScale? = null, high: Dp = 400.dp, asked: MutableList<String> = mutableListOf()) {
        val screens = (0 until count).map { PcScreen(it, "Screen ${it + 1}", it == 0, it * 1920, 0, 1920, 1080) }
        val ui = PaneUi(ScreenUi(ScreenPhase.Showing, ScreenInfo(screens, 0, 1280, 720)), Quality.WIFI, scale = scale)
        compose.setContent {
            TetherTheme(dark = true) {
                Box(Modifier.height(high)) {
                    ScreenPane(
                        ui, { _, _ -> }, {}, { asked += "settings" }, fullScreen = { asked += "full" },
                        pick = { asked += "pick" },
                    )
                }
            }
        }
        compose.waitForIdle()
    }

    private fun box(node: SemanticsNodeInteraction) = node.getUnclippedBoundsInRoot()

    @Test
    fun the_full_screen_button_is_under_the_picture_and_the_screen_first_in_the_row() {
        val asked = mutableListOf<String>()
        pane(2, asked = asked)
        val full = compose.onNodeWithContentDescription("Full screen")
        assertTrue(box(full).top >= box(compose.onNodeWithTag("preview")).bottom)
        assertEquals(48f, (box(full).right - box(full).left).value, 0.5f)
        full.performClick()
        compose.onNodeWithText("Screen 1").performClick()
        assertEquals(listOf("full", "pick"), asked)
        assertTrue(box(compose.onNodeWithText("Screen 1")).left < box(compose.onNodeWithText("720p · 30")).left)
    }

    @Test
    fun with_one_screen_there_is_nothing_to_choose() {
        pane(1)
        compose.onNodeWithText("Screen 1").assertDoesNotExist()
    }

    @Test
    fun a_scale_on_trial_leaves_only_its_two_buttons_and_full_screen() {
        pane(2, ScreenScale(0, 0, 125, 150, listOf(100, 125, 150), undo = 150))
        compose.onNodeWithText("Screen 1").assertDoesNotExist()
        compose.onNodeWithText("720p · 30").assertDoesNotExist()
        compose.onNodeWithText("Keep 125%").assertExists()
        compose.onNodeWithContentDescription("Full screen").assertExists()
    }

    @Test
    @Config(qualifiers = "w220dp-h800dp-xhdpi")
    fun short_of_room_the_button_stands_beside_the_picture() {
        pane(2, high = 170.dp)
        val (picture, full) = box(compose.onNodeWithTag("preview")) to box(compose.onNodeWithContentDescription("Full screen"))
        assertTrue(full.left >= picture.right)
        assertEquals(picture.bottom.value, full.bottom.value, 1f)
        assertTrue(full.right <= 220.dp)
    }

    @Test
    fun the_chosen_screen_is_asked_for_and_holds_when_the_preview_was_away() {
        val port = FakeScreenPort(ScreenPhase.Lost)
        val tools = tools(port)
        tools.prefs.on = true
        var chosen by mutableStateOf<Int?>(null)
        var here by mutableStateOf(true)
        compose.setContent {
            TetherTheme(dark = true) { if (here) ScreenPreview(tools, true, chosen = chosen, choose = { chosen = it }) }
        }
        compose.waitForIdle()
        chosen = 1
        compose.waitForIdle()
        here = false
        compose.waitForIdle()
        here = true
        compose.waitForIdle()
        assertEquals(listOf("null", "1", "1"), port.asked.map { Regex(""""screen":(\w+)""").find(it)!!.groupValues[1] })
    }
```

- [ ] **Step 2:** PHONE ScreenPickerTest, ScreenPreviewTest. Expected: does not compile.

- [ ] **Step 3: Write `ScreenPicker.kt`:**

```kotlin
/** Where the box of a screen is drawn, in dp. */
data class ScreenBox(val screen: PcScreen, val x: Float, val y: Float, val width: Float, val height: Float)

/** What a finger needs. */
private const val LEAST = 48f

/**
 * Boxes for [screens] as Windows has them, at most [width] wide and about [tallest] high.
 * To scale, unless one would be too small to touch: then the large ones give way.
 */
fun place(screens: List<PcScreen>, width: Float, tallest: Float): List<ScreenBox> {
    val known = screens.all { it.width > 0 && it.height > 0 } && screens.map { it.x to it.y }.distinct().size == screens.size
    if (!known) {
        val each = width / screens.size
        val high = (each * 9 / 16).coerceIn(LEAST, tallest)
        return screens.mapIndexed { i, screen -> ScreenBox(screen, i * each, 0f, each, high) }
    }
    val across = screens.map { it.x to it.x + it.width }
    val down = screens.map { it.y to it.y + it.height }
    fun length(of: List<Pair<Int, Int>>) = (of.maxOf { it.second } - of.minOf { it.first }).toFloat()
    val scale = minOf(width / length(across), tallest / length(down))
    val xs = axis(across, length(across) * scale, width)
    val ys = axis(down, length(down) * scale, tallest)
    return screens.mapIndexed { i, screen ->
        val (left, right) = across[i].let { xs.getValue(it.first) to xs.getValue(it.second) }
        val (top, bottom) = down[i].let { ys.getValue(it.first) to ys.getValue(it.second) }
        ScreenBox(screen, left, top, right - left, bottom - top)
    }
}

/**
 * Where each edge is drawn. The stretches between edges are flattened towards each other
 * until every screen's [spans] is long enough; if that is not enough, the whole grows.
 */
private fun axis(spans: List<Pair<Int, Int>>, length: Float, most: Float): Map<Int, Float> {
    val edges = spans.flatMap { listOf(it.first, it.second) }.distinct().sorted()
    fun drawn(power: Float, total: Float): Map<Int, Float> {
        val parts = edges.zipWithNext { a, b -> (b - a).toFloat().pow(power) }
        val unit = total / parts.sum()
        return edges.zip(parts.runningFold(0f) { sum, part -> sum + part * unit }).toMap()
    }
    fun good(at: Map<Int, Float>) = spans.all { at.getValue(it.second) - at.getValue(it.first) >= LEAST - 0.05f }
    for (total in listOf(length, maxOf(length, most))) {
        for (tenth in 10 downTo 0) drawn(tenth / 10f, total).let { if (good(it)) return it }
    }
    return drawn(0f, LEAST * (edges.size - 1))
}

@Composable
fun ScreenPickerSheet(screens: List<PcScreen>, shown: Int?, pick: (Int) -> Unit, onDismiss: () -> Unit) =
    Sheet(onDismiss) { ScreenPicker(screens, shown, pick) }

@Composable
fun ScreenPicker(screens: List<PcScreen>, shown: Int?, pick: (Int) -> Unit) {
    val colors = LocalColors.current
    Label("Screen to show", inter(19f, 750), Modifier.padding(bottom = 14.dp))
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val boxes = place(screens, maxWidth.value, 200f)
        val wide = boxes.maxOf { it.x + it.width }
        Box(Modifier.align(Alignment.TopCenter).size(wide.dp, boxes.maxOf { it.y + it.height }.dp)) {
            boxes.forEach { box ->
                val on = box.screen.id == shown
                val shape = RoundedCornerShape(10.dp)
                Box(
                    Modifier
                        .offset(box.x.dp, box.y.dp)
                        .size(box.width.dp, box.height.dp)
                        .selectable(on, role = Role.RadioButton) { pick(box.screen.id) }
                        .padding(3.dp)
                        .clip(shape)
                        .background(if (on) colors.selected else colors.raise)
                        .border(if (on) 2.dp else 1.dp, if (on) colors.accent else colors.line, shape)
                        .padding(4.dp),
                    Alignment.Center,
                ) {
                    val size = if (box.screen.width > 0) "\n${box.screen.width} × ${box.screen.height}" else ""
                    TextUpTo {
                        Label(
                            box.screen.name + size, inter(12f, 650, 1.35f),
                            color = if (on) colors.onSelected else colors.text, align = TextAlign.Center, lines = 2,
                        )
                    }
                }
            }
        }
    }
}
```

- [ ] **Step 4: The row.** In `ScreenPane.kt`, `message` moves up to the start of `Column`. The full screen button leaves the picture and becomes

```kotlin
@Composable
private fun FullScreenButton(high: Dp, onClick: () -> Unit) {
    val colors = LocalColors.current
    Box(
        Modifier
            .size(48.dp, high)
            .clip(RoundedCornerShape(12.dp))
            .background(colors.card)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "Full screen" },
        Alignment.Center,
    ) { Glyph(R.drawable.ic_fullscreen, 22.dp, colors.text) }
}
```

The picture's box is drawn in a `Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.Bottom)`, with `val beside = !roomy && message == null`, `val widest = if (beside) maxWidth - 56.dp else maxWidth`, `width = minOf(widest, tallest * shape)`, and after the picture `if (beside) FullScreenButton(48.dp, fullScreen)`. The row of choices:

```kotlin
                } else {
                    val screens = info?.screens.orEmpty()
                    if (screens.size > 1) {
                        Chip(
                            screens.firstOrNull { it.id == info?.screen }?.name ?: "Screen", "Screen to show",
                            Modifier.weight(1f), pick, R.drawable.ic_monitor,
                        )
                    }
                    Chip(ui.quality.label, "Preview settings", Modifier.weight(1f), settings)
                    if (scale != null) Chip("Scale ${scale.percent}%", "PC display scale", Modifier.weight(1f), settings)
                }
                if (message == null) FullScreenButton(40.dp, fullScreen)
```

`Chip` gets `icon: Int? = null`, drawn at 16 dp before its label in a `Row(spacedBy(6.dp))`, and `.padding(horizontal = 6.dp)`. A long name is cut with an ellipsis, as `Label(lines = 1)` does. `PreviewSettings` and its sheet lose `screens`, `shown`, `onScreen` and the block "Screen shown"; correct their calls in the tests.

- [ ] **Step 5: Carry the choice.** `ScreenPreview`: the local `screen` goes; `chosen` and `choose` take its place (`nextScreen` calls `choose(…)` until task 8). `var picking by remember { mutableStateOf(false) }`, `pick = { picking = true }`, and

```kotlin
    if (picking) {
        ScreenPickerSheet(ui.info?.screens.orEmpty(), ui.info?.screen, {
            choose(it)
            picking = false
        }) { picking = false }
    }
```

with a `LaunchedEffect((ui.info?.screens?.size ?: 0) > 1) { if ((ui.info?.screens?.size ?: 0) < 2) picking = false }`. In `KeysTab`: `var shownScreen by remember { mutableStateOf<Int?>(null) }`, `chosen = shownScreen, choose = { shownScreen = it }`.

- [ ] **Step 6: Pictures.** `keys-preview` now shows the new row (its `pane` has two screens). New: `keys-preview-one-screen`, `screen-picker` (two 2560 by 1440 side by side), `screen-picker-uneven`, `screen-picker-large` (text 2), `screen-picker` in light, each `show { Column(Modifier.padding(18.dp)) { ScreenPicker(…) } }`.

- [ ] **Step 7:** PHONE ScreenPickerTest, ScreenPreviewTest, ScreenshotTest. Expected: all pass. Compare with `design/screen-preview/board.png`. Commit: `git commit -m "Phone: choose the PC's screen from the preview, and full screen from under it"`.

---

### Task 8: Fit and Fill in full screen

**Files:**
- Create: `K/ui/screen/FillView.kt`, `res/drawable/ic_move.xml`, `T/FillViewTest.kt`
- Modify: `K/ui/screen/FullScreen.kt`, `K/ui/screen/ScreenPreview.kt`, `K/screen/ScreenPrefs.kt`, `T/ScreenPreviewTest.kt`, `T/ScreenshotTest.kt`

**Interfaces:**
- Consumes: task 7 `choose`.
- Produces: `fun pictureSize(viewWidth: Float, viewHeight: Float, shape: Float, fill: Boolean): Pair<Float, Float>`; `fun startAt(view: Float, picture: Float, pointer: Float?): Float`; `fun within(at: Float, view: Float, picture: Float): Float`; `fun follow(at: Float, view: Float, picture: Float, pointer: Float): Float`; `ScreenPrefs.fill: Boolean`; `FullActions(…, screen: (Int) -> Unit, fill: (Boolean) -> Unit)` in place of `nextScreen`; `FullScreen(ui, touch, fill, onSurface, actions)` and `FullScreenContent(ui, touch, onSurface, actions, menuAtFirst = false, fill = false)`.

- [ ] **Step 1: Write the failing tests**, `FillViewTest.kt`:

```kotlin
package app.tether.phone

import app.tether.phone.ui.screen.follow
import app.tether.phone.ui.screen.pictureSize
import app.tether.phone.ui.screen.startAt
import app.tether.phone.ui.screen.within
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FillViewTest {
    private fun near(expected: Pair<Float, Float>, was: Pair<Float, Float>) {
        assertEquals(expected.first, was.first, 0.5f)
        assertEquals(expected.second, was.second, 0.5f)
    }

    @Test
    fun fit_shows_all_of_it_and_fill_leaves_no_bar() {
        near(683f to 384f, pictureSize(824f, 384f, 16f / 9, fill = false))
        near(824f to 463.5f, pictureSize(824f, 384f, 16f / 9, fill = true))
        near(824f to 515f, pictureSize(824f, 384f, 16f / 10, fill = true))
        // Wider than the phone: some of its width is lost instead.
        near(1365f to 384f, pictureSize(824f, 384f, 32f / 9, fill = true))
        near(824f to 1465f, pictureSize(824f, 384f, 9f / 16, fill = true))
        // About 83% of the height of a 16:9 screen is seen on a 19.3:9 phone.
        assertEquals(0.83f, 384f / pictureSize(824f, 384f, 16f / 9, true).second, 0.005f)
    }

    @Test
    fun the_picture_follows_the_pointer_only_near_an_edge_and_never_past_its_own() {
        val (view, picture) = 400f to 600f
        // In the middle of the view: still.
        assertEquals(-100f, follow(-100f, view, picture, 0.5f), 0.01f)
        // 60 (15%) from the lower edge of the view is as near as it gets.
        assertEquals(400f - 60 - 0.8f * 600, follow(-100f, view, picture, 0.8f), 0.01f)
        assertEquals(60f - 0.2f * 600, follow(-150f, view, picture, 0.2f), 0.01f)
        assertEquals(-200f, follow(-100f, view, picture, 1f), 0.01f)
        assertEquals(0f, follow(-100f, view, picture, 0f), 0.01f)
    }

    @Test
    fun a_side_with_nothing_to_slide_stays_in_the_middle() {
        assertEquals(50f, follow(-30f, 400f, 300f, 1f), 0.01f)
        assertEquals(50f, within(-30f, 400f, 300f), 0.01f)
        assertEquals(0f, startAt(400f, 400f, 0.9f), 0.01f)
    }

    @Test
    fun it_starts_at_the_pointer_or_in_the_middle() {
        assertEquals(-100f, startAt(400f, 600f, null), 0.01f)
        assertEquals(-200f, startAt(400f, 600f, 0.9f), 0.01f)
        assertEquals(-40f, startAt(400f, 600f, 0.4f), 0.01f)
    }

    @Test
    fun wherever_the_pointer_goes_it_is_seen() {
        var at = startAt(384f, 463.5f, null)
        for (step in 0..200) {
            val pointer = (step % 100) / 99f
            at = follow(at, 384f, 463.5f, pointer)
            val seen = at + pointer * 463.5f
            assertTrue("$pointer at $seen", seen in -0.1f..384.1f)
        }
    }
}
```

In `ScreenPreviewTest`, its `full(…)` helper gets `fill: Boolean = false, pointer: Pair<Float, Float>? = null, screens: List<PcScreen> = listOf(main)` handed on, and `menuAtFirst`:

```kotlin
    /** The PC's pixel under a touch at [at] of the view, in Fill. */
    private fun touched(at: Offset): Pair<Int, Int> {
        val sent = mutableListOf<InputEvent>()
        full(touch = true, sent, fill = true)
        compose.onNodeWithTag("full").performTouchInput { down(Offset(width * at.x, height * at.y)); up() }
        compose.waitForIdle()
        return (sent.first() as InputEvent.Touch).let { it.x to it.y }
    }

    // 800 by 450 is 16:9; at 400 high the picture is 450 high and 25 are cut above and below.
    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun in_fill_a_touch_lands_on_what_is_under_the_finger() {
        val (x, y) = touched(Offset(0.5f, 0.5f))
        assertEquals(-960f, x.toFloat(), 2f)
        assertEquals(540f, y.toFloat(), 2f)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun in_fill_the_corner_is_where_the_cut_is() {
        val (x, y) = touched(Offset(0f, 0f))
        assertEquals(-1920f, x.toFloat(), 2f)
        assertEquals(25f / 450 * 1080, y.toFloat(), 3f)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_handle_slides_the_picture_only_with_fill_and_touch() {
        full(touch = true, mutableListOf(), fill = true)
        fun top() = compose.onNodeWithTag("full picture").getUnclippedBoundsInRoot().top.value
        assertEquals(-25f, top(), 1f)
        compose.onNodeWithContentDescription("Slide the picture").performTouchInput {
            down(center); repeat(10) { moveBy(Offset(0f, 20.dp.toPx())) }; up()
        }
        compose.waitForIdle()
        assertEquals(0f, top(), 1f)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun as_a_touchpad_the_picture_follows_the_pointer_and_has_no_handle() {
        full(touch = false, mutableListOf(), fill = true, pointer = 0.5f to 1f)
        compose.onNodeWithContentDescription("Slide the picture").assertDoesNotExist()
        assertEquals(-50f, compose.onNodeWithTag("full picture").getUnclippedBoundsInRoot().top.value, 1f)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_menu_chooses_fit_or_fill_and_the_screen() {
        val asked = mutableListOf<String>()
        full(
            touch = false, mutableListOf(),
            FullActions(fill = { asked += "fill $it" }, screen = { asked += "screen $it" }),
            screens = listOf(main, main.copy(id = 1, name = "Screen 2", x = 0)),
        )
        compose.onNodeWithContentDescription("Options").performClick()
        compose.onNodeWithText("Fit").assertIsSelected()
        compose.onNodeWithText("Fill").performScrollTo().performClick()
        compose.onNodeWithText("Screen 2").performScrollTo().performClick()
        assertEquals(listOf("fill true", "screen 1"), asked)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_buttons_fade_on_the_picture_and_a_tap_on_a_faded_one_works() {
        compose.mainClock.autoAdvance = false
        full(touch = false, mutableListOf(), fill = true)
        fun faded() = compose.onNodeWithTag("side buttons").fetchSemanticsNode().config[Faded]
        compose.mainClock.advanceTimeBy(2_500)
        assertFalse(faded())
        compose.mainClock.advanceTimeBy(1_000)
        assertTrue(faded())
        compose.onNodeWithContentDescription("Options").performClick()
        compose.mainClock.advanceTimeBy(5_000)
        assertFalse("not with the menu open", faded())
        compose.onNodeWithText("Exit full screen").assertExists()
    }

    @Test
    @Config(qualifiers = "w900dp-h400dp-land-xhdpi")
    fun the_buttons_do_not_fade_on_a_bar() {
        compose.mainClock.autoAdvance = false
        full(touch = false, mutableListOf())
        compose.mainClock.advanceTimeBy(10_000)
        assertFalse(compose.onNodeWithTag("side buttons").fetchSemanticsNode().config[Faded])
    }

    @Test
    fun the_choice_of_fill_is_kept_and_starts_as_fit() {
        val app = RuntimeEnvironment.getApplication()
        assertFalse(ScreenPrefs(app).fill)
        ScreenPrefs(app).fill = true
        assertTrue(ScreenPrefs(app).fill)
    }
```

- [ ] **Step 2:** PHONE FillViewTest, ScreenPreviewTest. Expected: does not compile.

- [ ] **Step 3: Write `FillView.kt`:**

```kotlin
package app.tether.phone.ui.screen

/*
 * Where the PC's picture is in full screen. One axis at a time: `view` is what the phone
 * has, `picture` what the picture takes, `at` where the picture begins (nought or less
 * when it is the longer one), `pointer` a part of the picture from 0 to 1.
 */

/** The pointer is kept this part of the view away from an edge. */
private const val MARGIN = 0.15f

/** All of the picture in the view, or no bar beside it. [shape] is width by height. */
fun pictureSize(viewWidth: Float, viewHeight: Float, shape: Float, fill: Boolean): Pair<Float, Float> {
    val width = if (fill) maxOf(viewWidth, viewHeight * shape) else minOf(viewWidth, viewHeight * shape)
    return width to width / shape
}

/** [at], but with no bar where there is picture left, and in the middle where there is not. */
fun within(at: Float, view: Float, picture: Float): Float =
    if (picture <= view) (view - picture) / 2 else at.coerceIn(view - picture, 0f)

fun startAt(view: Float, picture: Float, pointer: Float?): Float =
    within(view / 2 - (pointer ?: 0.5f) * picture, view, picture)

/** Slide just enough to keep the pointer clear of the edges of the view. */
fun follow(at: Float, view: Float, picture: Float, pointer: Float): Float {
    val margin = view * MARGIN
    val seen = at + pointer * picture
    return within(at + seen.coerceIn(margin, view - margin) - seen, view, picture)
}
```

- [ ] **Step 4: Use it in `FullScreenContent`.** `ScreenPrefs` gets

```kotlin
    /** In full screen the picture leaves no bars and is slid instead. */
    var fill: Boolean
        get() = prefs.getBoolean("fill", false)
        set(value) = prefs.edit().putBoolean("fill", value).apply()
```

The outermost `Box` of the content becomes a `BoxWithConstraints` (same modifiers), so that the picture and the buttons know the same numbers. At its start:

```kotlin
        val view = Size(constraints.maxWidth.toFloat(), constraints.maxHeight.toFloat())
        val (width, height) = pictureSize(view.width, view.height, shape, fill)
        val pointer = ui.screen.pointer
        // Begins afresh with another screen, another shape of the room or another choice.
        var at by remember(view, width, height, info?.screen) {
            mutableStateOf(
                Offset(startAt(view.width, width, pointer?.first), startAt(view.height, height, pointer?.second)),
            )
        }
        // By touch the picture stays: it would move away under the finger.
        LaunchedEffect(pointer, touch, view, width, height, info?.screen) {
            if (!touch && pointer != null) {
                at = Offset(
                    follow(at.x, view.width, width, pointer.first), follow(at.y, view.height, height, pointer.second),
                )
            }
        }
        val slide = { by: Offset ->
            at = Offset(within(at.x + by.x, view.width, width), within(at.y + by.y, view.height, height))
        }
        val covered = at.x + width > view.width - with(LocalDensity.current) { 58.dp.toPx() }
```

The box "full" is a plain `Box(Modifier.fillMaxSize().testTag("full").then(pad))`, and in it

```kotlin
            val (wide, high) = with(LocalDensity.current) { width.toDp() to height.toDp() }
            Box(
                Modifier
                    .wrapContentSize(Alignment.TopStart, unbounded = true)
                    .offset { IntOffset(at.x.roundToInt(), at.y.roundToInt()) }
                    .size(wide, high)
                    .testTag("full picture")
                    .then(onPicture),
            ) {
                Picture(onSurface)
                Pointer(pointer)
            }
```

`onPicture` stays as it is: `touches` measures the picture itself, so a touch is right in both. In Fit the numbers are today's.

`ic_move.xml`: `M12 3v18M3 12h18M9 6l3-3 3 3M9 18l3 3 3-3M6 9l-3 3 3 3M18 9l3 3-3 3`. The buttons:

```kotlin
/** For the tests: alpha is not in the semantics. */
internal val Faded = SemanticsPropertyKey<Boolean>("Faded")

            val reader = remember(context) {
                context.getSystemService(AccessibilityManager::class.java)?.isTouchExplorationEnabled == true
            }
            var stirred by remember { mutableIntStateOf(0) }
            var faded by remember { mutableStateOf(false) }
            LaunchedEffect(stirred, menu, covered, reader) {
                faded = false
                if (menu || reader || !covered) return@LaunchedEffect
                delay(FADES_AFTER_MS)
                faded = true
            }
            val alpha by animateFloatAsState(if (faded) 0.4f else 1f, label = "side buttons")
            Column(
                Modifier
                    .testTag("side buttons")
                    .semantics { this[Faded] = faded }
                    .graphicsLayer { this.alpha = alpha }
                    .pointerInput(Unit) {
                        awaitPointerEventScope {
                            while (true) {
                                awaitPointerEvent(PointerEventPass.Initial)
                                stirred++
                            }
                        }
                    },
                Arrangement.spacedBy(10.dp),
            ) {
                // Options and Keyboard as today, then:
                if (fill && touch) SlideHandle(slide)
            }
```

with `private const val FADES_AFTER_MS = 3_000L` and

```kotlin
@Composable
private fun SlideHandle(slide: (Offset) -> Unit) {
    val current by rememberUpdatedState(slide)
    Box(
        Modifier
            .size(48.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(SHADE)
            .semantics { contentDescription = "Slide the picture" }
            .pointerInput(Unit) {
                detectDragGestures { change, by ->
                    change.consume()
                    current(by)
                }
            },
        Alignment.Center,
    ) { Glyph(R.drawable.ic_move, 22.dp, Color.White) }
}
```

- [ ] **Step 5: The menu.** Under the line that explains the touch mode, in place of the row "Screen: …":

```kotlin
            Label("Picture", inter(12.5f, 650), color = colors.muted)
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
                Choice(!fill, { actions.fill(false) }, Modifier.weight(1f)) { Label("Fit", inter(13f, 700), lines = 1) }
                Choice(fill, { actions.fill(true) }, Modifier.weight(1f)) { Label("Fill", inter(13f, 700), lines = 1) }
            }
            val screens = ui.screen.info?.screens.orEmpty()
            if (screens.size > 1) {
                Label("Screen", inter(12.5f, 650), color = colors.muted)
                screens.chunked(3).forEach { row ->
                    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
                        row.forEach { each ->
                            Choice(each.id == shown?.id, { actions.screen(each.id) }, Modifier.weight(1f)) {
                                Label(each.name, inter(13f, 700), lines = 1)
                            }
                        }
                    }
                }
            }
```

`Menu` takes `fill`. `ScreenPreview`: `var fill by remember { mutableStateOf(tools.prefs.fill) }`, `fill = { fill = it; tools.prefs.fill = it }`, `screen = choose`; `nextScreen` goes everywhere.

- [ ] **Step 6: Pictures.** The `full(…)` helper gets `fill`. New: `full-screen-fill`, `full-screen-fill-touch` (handle), `full-screen-menu` (now with Picture and Screen), `full-screen-menu-large` (text 2). `full-screen` is the same as before.

- [ ] **Step 7:** PHONE FillViewTest, ScreenPreviewTest, ScreenshotTest. Expected: all pass, among them the old `fingers_on_the_picture_are_fingers_on_that_screen_of_the_pc` unchanged. Commit: `git commit -m "Phone: full screen can fill the phone, and shows any of the PC's screens"`.

---

### Task 9: Trial of the notification on the real phone

Decides whether task 10 is built. **Needs the owner: the phone connected by USB, and a yes to installing this small test app.** Done by the lead.

**Files:** `design/notice-trial/` beside the repository (outside the repository, never committed): a Gradle project of its own with Tether's wrapper and plugin version.

- [ ] **Step 1:** `settings.gradle.kts`, `build.gradle.kts`, `gradle.properties` (`android.useAndroidX=true`) and the wrapper copied from `tether/android`:

```kotlin
// settings.gradle.kts
pluginManagement { repositories { google(); mavenCentral(); gradlePluginPortal() } }
dependencyResolutionManagement { repositories { google(); mavenCentral() } }
rootProject.name = "NoticeTrial"
```

```kotlin
// build.gradle.kts
plugins { id("com.android.application") version "9.5.3" }
android {
    namespace = "trial.notice"
    compileSdk { version = release(37) { minorApiLevel = 1 } }
    buildToolsVersion = "37.0.0"
    defaultConfig { applicationId = "trial.notice"; minSdk = 31; targetSdk = 37; versionCode = 1; versionName = "1" }
}
```

```xml
<!-- src/main/AndroidManifest.xml -->
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-permission android:name="android.permission.POST_NOTIFICATIONS" />
    <uses-permission android:name="android.permission.FOREGROUND_SERVICE" />
    <uses-permission android:name="android.permission.FOREGROUND_SERVICE_SPECIAL_USE" />
    <application android:label="Notice trial">
        <activity android:name=".Main" android:exported="true">
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
        <service android:name=".Trial" android:exported="false" android:foregroundServiceType="specialUse">
            <property android:name="android.app.PROPERTY_SPECIAL_USE_FGS_SUBTYPE" android:value="trial" />
        </service>
    </application>
</manifest>
```

```kotlin
// src/main/kotlin/trial/notice/Trial.kt
package trial.notice

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.os.Bundle
import android.util.Log

class Main : Activity() {
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        requestPermissions(arrayOf("android.permission.POST_NOTIFICATIONS"), 1)
    }

    override fun onRequestPermissionsResult(code: Int, names: Array<String>, results: IntArray) {
        startForegroundService(Intent(this, Trial::class.java))
    }
}

/** 1 is the service's own notice, 2 the ordinary one. What happens is in the log, tag "trial". */
class Trial : Service() {
    private val manager get() = getSystemService(NotificationManager::class.java)

    override fun onBind(intent: Intent?) = null

    private fun ask(what: String) = PendingIntent.getService(
        this, 0, Intent(this, Trial::class.java).setAction(what), PendingIntent.FLAG_IMMUTABLE,
    )

    private fun notice(id: Int, title: String): Notification {
        manager.createNotificationChannel(NotificationChannel("trial", "Trial", NotificationManager.IMPORTANCE_LOW))
        return Notification.Builder(this, "trial")
            .setSmallIcon(android.R.drawable.ic_menu_share)
            .setContentTitle(title)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setDeleteIntent(ask("cleared $id"))
            .addAction(Notification.Action.Builder(null, "Hide", ask("hide $id")).build())
            .build()
    }

    private fun there() = manager.activeNotifications.map { it.id }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (val what = intent?.action) {
            null -> startForeground(1, notice(1, "1: the service's own"))
            "cleared 1", "cleared 2" -> manager.notify(2, notice(2, "2: ordinary, posted again"))
            else -> manager.cancel(what.last().digitToInt())
        }
        mainExecutor.execute { Log.i("trial", "${intent?.action ?: "start"} -> shown ${there()}") }
        return START_STICKY
    }
}
```

- [ ] **Step 2:** Build with `./gradlew assembleDebug`. Ask the owner for the yes. Then `adb install`, `adb shell am start -n trial.notice/.Main`, `adb logcat -s trial`.

- [ ] **Step 3:** With the owner, write down for each what is seen and logged:

| Do | Must be so for task 10 |
| --- | --- |
| Hide on notice 1 | It stays (this is why Hide needs the second notice). If it goes, one notice is enough: tell the owner, simplify |
| Clear all with 1 there | "cleared 1", then 2 is there |
| Clear all with 2 there | "cleared 2", 2 is there again |
| Swipe 2 away | "cleared 2", 2 is there again |
| Hide on 2 | It goes and stays away; no "cleared 2" |
| `adb shell dumpsys activity services trial.notice` after that | `isForeground=true` still |
| Ten minutes with the phone locked | The service still runs |

- [ ] **Step 4:** `adb uninstall trial.notice`. Add a dated line with the result to the preview spec's section 4 in place of "Both must be proven…". If one fails, stop here and bring it to the owner.

---

### Task 10: The notification that stays, with Hide

Only after task 9 has passed.

**Files:**
- Create: `K/clip/SyncNotice.kt`, `T/SyncNoticeTest.kt`
- Modify: `K/clip/Notices.kt`, `K/clip/ClipboardEngine.kt:615-690,853`, `K/clip/Clipboard.kt`, `K/quick/SwitchReceiver.kt`, `res/values/strings.xml`

**Interfaces:**
- Consumes: the result of task 9.
- Produces: `class SyncNotice(notices: Notices)` with `started()`, `stopped()`, `show(status, audioOn)`, `cleared(status, audioOn)`, `hide()`; `Notices.returned(status, audioOn)`, `Notices.cancelReturned()`, `Notices.RETURNED_ID = 45`; `Clipboard.noticeCleared()`, `Clipboard.hideNotice()`; `SwitchReceiver.CLEARED`, `SwitchReceiver.HIDE`.

- [ ] **Step 1: Write the failing tests**, `SyncNoticeTest.kt`:

```kotlin
@RunWith(RobolectricTestRunner::class)
class SyncNoticeTest {
    private val app = RuntimeEnvironment.getApplication()
    private val manager = shadowOf(app.getSystemService(NotificationManager::class.java))
    private val notices = Notices(app)
    private val notice = SyncNotice(notices)

    /** As [ClipService] does it. */
    private fun start() {
        notices.update(SyncStatus.Synced)
        notice.started()
    }

    /** What the person's Clear all, or a swipe, does: Android takes it away and tells. */
    private fun clear(id: Int) {
        val told = shadowOf(manager.getNotification(id).deleteIntent).savedIntent.action
        assertEquals(SwitchReceiver.CLEARED, told)
        app.getSystemService(NotificationManager::class.java).cancel(id)
        notice.cleared(SyncStatus.Synced, true)
    }

    private fun shown() = listOf(Notices.SERVICE_ID, Notices.RETURNED_ID).filter { manager.getNotification(it) != null }
    private fun labels(id: Int) = manager.getNotification(id).actions.map { it.title.toString() }

    @Test
    fun a_cleared_notice_comes_back_each_time_with_hide() {
        start()
        assertEquals(listOf(Notices.SERVICE_ID), shown())
        clear(Notices.SERVICE_ID)
        repeat(3) {
            assertEquals(listOf(Notices.RETURNED_ID), shown())
            assertEquals(listOf("Hide", "Sync off", "Audio off"), labels(Notices.RETURNED_ID))
            clear(Notices.RETURNED_ID)
        }
    }

    @Test
    fun hide_takes_it_away_until_sync_starts_again() {
        start()
        clear(Notices.SERVICE_ID)
        notice.hide()
        assertEquals(emptyList<Int>(), shown())
        notice.show(SyncStatus.Waiting, null)
        assertEquals("a change does not bring it back", emptyList<Int>(), shown())
        // Android tells of an older clearing only now.
        notice.cleared(SyncStatus.Synced, true)
        assertEquals(emptyList<Int>(), shown())
        notice.stopped()
        start()
        assertEquals(listOf(Notices.SERVICE_ID), shown())
    }

    @Test
    fun a_change_is_shown_on_the_one_that_is_there() {
        start()
        notice.show(SyncStatus.Waiting, null)
        assertEquals(listOf(Notices.SERVICE_ID), shown())
        clear(Notices.SERVICE_ID)
        notice.show(SyncStatus.Waiting, null)
        assertEquals(listOf(Notices.RETURNED_ID), shown())
        assertEquals(listOf("Hide", "Sync off"), labels(Notices.RETURNED_ID))
    }

    @Test
    fun the_service_started_again_shows_its_own_and_only_that() {
        start()
        clear(Notices.SERVICE_ID)
        start()
        assertEquals(listOf(Notices.SERVICE_ID), shown())
    }

    @Test
    fun a_clear_that_comes_after_the_end_shows_nothing() {
        start()
        clear(Notices.SERVICE_ID)
        notice.stopped()
        assertEquals(listOf<Int>(), shown() - Notices.SERVICE_ID)
        notice.cleared(SyncStatus.Off, null)
        notice.hide()
        notice.show(SyncStatus.Off, null)
        assertEquals(null, manager.getNotification(Notices.RETURNED_ID))
    }

    @Test
    fun hide_needs_no_unlocking_and_the_switches_still_do() {
        start()
        clear(Notices.SERVICE_ID)
        val actions = manager.getNotification(Notices.RETURNED_ID).actions
        assertEquals(listOf(false, true, true), actions.map { it.isAuthenticationRequired })
        assertTrue(manager.getNotification(Notices.RETURNED_ID).flags and Notification.FLAG_ONGOING_EVENT != 0)
    }
}
```

- [ ] **Step 2:** PHONE SyncNoticeTest. Expected: does not compile.

- [ ] **Step 3: Write `SyncNotice.kt`:**

```kotlin
package app.tether.phone.clip

/**
 * Which notice says that sync runs.
 *
 * Clear all takes the service's own notice away, and an app may not take that one away
 * itself. So once it was cleared an ordinary notice takes its place, which comes back when
 * it is cleared and goes for good, until sync starts again, with its button Hide.
 */
class SyncNotice(private val notices: Notices) {
    private enum class State { Off, Normal, Returned, Hidden }

    private var state = State.Off

    /** The service runs and shows its own notice. */
    @Synchronized
    fun started() {
        state = State.Normal
        notices.cancelReturned()
    }

    /** The service's own notice goes with it. */
    @Synchronized
    fun stopped() {
        state = State.Off
        notices.cancelReturned()
    }

    /** There is something new to say. */
    @Synchronized
    fun show(status: SyncStatus, audioOn: Boolean?) = when (state) {
        State.Normal -> notices.update(status, audioOn)
        State.Returned -> notices.returned(status, audioOn)
        // The other one would bring back what was hidden.
        State.Off, State.Hidden -> Unit
    }

    /** By Clear all or by a swipe: Android does not say which. */
    @Synchronized
    fun cleared(status: SyncStatus, audioOn: Boolean?) {
        if (state == State.Off || state == State.Hidden) return
        state = State.Returned
        notices.returned(status, audioOn)
    }

    @Synchronized
    fun hide() {
        if (state != State.Returned) return
        state = State.Hidden
        notices.cancelReturned()
    }
}
```

- [ ] **Step 4: `Notices.kt`.** `service(…)` is built from a shared builder, with today's result plus the delete intent:

```kotlin
    /** [audioOn] is what the PC last said of the phone's sound; `null` shows no button for it. */
    fun service(status: SyncStatus, audioOn: Boolean? = null): Notification = running(status, audioOn, hide = false)

    /** In place of the service's own, once that was cleared. */
    fun returned(status: SyncStatus, audioOn: Boolean?) = post(RETURNED_ID, running(status, audioOn, hide = true))

    fun cancelReturned() = manager.cancel(RETURNED_ID)

    private fun running(status: SyncStatus, audioOn: Boolean?, hide: Boolean): Notification {
        val connected = status == SyncStatus.Synced || status == SyncStatus.OffOnPc
        return builder()
            .setContentTitle(context.getString(R.string.clip_channel))
            .setContentText(context.getString(line(status)))
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setDeleteIntent(tell(SwitchReceiver.CLEARED))
            .apply {
                // Hiding changes nothing but this notice, so it needs no unlocking.
                if (hide) addAction(button(R.drawable.ic_close, R.string.quick_hide, SwitchReceiver.HIDE, unlock = false))
            }
            .addAction(button(R.drawable.ic_sync_off, R.string.quick_sync_off, SwitchReceiver.SYNC_OFF))
            .apply { if (connected) audioButton(audioOn)?.let(::addAction) }
            .build()
    }

    private fun tell(what: String) = PendingIntent.getBroadcast(
        context, 0, Intent(context, SwitchReceiver::class.java).setAction(what), PendingIntent.FLAG_IMMUTABLE,
    )
```

`button(icon, label, what, unlock: Boolean = true)` uses `tell(what)` and `setAuthenticationRequired(unlock)`. `const val RETURNED_ID = 45`. `strings.xml`: `<string name="quick_hide">Hide</string>`.

- [ ] **Step 5: Join it up.** `Clipboard`:

```kotlin
    /** Sync's notification was cleared by the person. */
    fun noticeCleared() {}
    /** Its button Hide. */
    fun hideNotice() {}
```

`ClipboardEngine`: `private val notice = SyncNotice(notices)`; `showStatus()` is `notice.show(_status.value, app.audioOn())`; `serviceStarted()` begins with `notice.started()`, before `if (serving) return` (the service has just shown its own notice in either case); `serviceStopped()` calls `notice.stopped()` after `serving = false`; the two overrides call `notice.cleared(_status.value, app.audioOn())` and `notice.hide()`. `SwitchReceiver`: `CLEARED -> app.clipboard.noticeCleared()`, `HIDE -> app.clipboard.hideNotice()`, `const val CLEARED = "app.tether.phone.NOTICE_CLEARED"`, `const val HIDE = "app.tether.phone.HIDE_NOTICE"`.

- [ ] **Step 6:** PHONE SyncNoticeTest, QuickSwitchTest, ResumeNoticeTest. Expected: all pass, the old ones unchanged. Commit: `git commit -m "Phone: Clear all leaves the sync notification there, and Hide takes it away"`.

---

### Task 11: Together, and ready to try

Done by the lead, after tasks 1 to 8 and 10 are merged into `touchpad-0.8`.

**Files:** `Cargo.toml`, `Cargo.lock`, `app/tauri.conf.json`, `android/app/build.gradle.kts`, `docs/NOT-TESTED.md`

- [ ] **Step 1:** Versions: `0.11.0` in `Cargo.toml` and `tauri.conf.json` (then `cargo check --workspace` so that `Cargo.lock` follows), `versionCode = 17`, `versionName = "0.8.0"`.

- [ ] **Step 2:** At the end of `docs/NOT-TESTED.md`:

```markdown
## Touchpad, preview and notification (PC 0.11.0, phone 0.8.0)

The rules are tested alone and over the real link on one machine; the screens as pictures.
Only the real phone and PC show:

- Whether a smooth pointer feels better on mobile data, and whether 200 ms is right.
- Pinching at 24 dp a notch, and what programs do with Ctrl and the wheel.
- Whether three fingers are caught within 300 ms, and that Samsung leaves them to the app.
- Android's edge gestures against the touch area, the handles of Arrange and full screen.
- The vibration when a row is lifted and changes places.
- How Fill slides, how sharp it is, and the fading buttons.
- The notification over days: One UI may treat a notice that comes back in its own way.
```

- [ ] **Step 3:** RUST ALL, PHONE ALL, `node app/ui-test/test.js`, `phones.js`, `tray.js`. Expected: nothing fails; lint has 0 errors. State the numbers.

- [ ] **Step 4:** Old with new: `git worktree add ../tether-old 445fc1e`. Run the pretend PC of each side (`cargo run -p tether-link --example fake-pc`) against the phone side of the other (`ToolsNativeTest` run from each worktree with the other's library): moves, clicks, keys and held keys work both ways; the new phone sends no `over` and no `middle` to the old PC. Remove the worktree after.

- [ ] **Step 5:** On the owner's PC, without installing: run the new PC build's `input` calls against a scratch window (`ci/input.ps1` shows how) and see a middle click arrive (`WM_MBUTTONDOWN`) and a glide of 300 pixels end exactly there. Ask first: it moves the real pointer.

- [ ] **Step 6:** A fresh reviewer reads the whole branch against both specs (`superpowers:requesting-code-review`). Fix what holds.

- [ ] **Step 7:** Look at every picture against the drawings in `design/`. Build the PC installer and the signed phone app (lead only, key from `signing`), check the signer is the same as that of 0.7.0 with `apksigner verify --print-certs`, and that neither the key nor the password is in the tree, the logs or the app.

- [ ] **Step 8:** Commit: `git commit -am "PC 0.11.0 and phone 0.8.0"`. Show the owner the pictures, the test numbers, what could not be tested, and the two files. **Ask before installing on the PC or the phone, before pushing and before any release.**
