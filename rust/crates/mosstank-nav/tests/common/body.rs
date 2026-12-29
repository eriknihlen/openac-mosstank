//! A client in memory whose character has a real body: the client's own
//! motor and movement controller on flat ground, stepped the way a session
//! steps them, and moved over the ground by the motions it plays, as an
//! animated character is. Each pass moves the body first and then raises the plugin
//! ticks that are due, none or several, with one wall time for the pass.
#![allow(dead_code)]

use std::cell::RefCell;
use std::rc::Rc;

use ac_motion::motion_command::{READY, RUN_FORWARD, SIDE_STEP_RIGHT, TURN_RIGHT, WALK_FORWARD};
use ac_motion::{RUN_ANIM_SPEED, SIDESTEP_ANIM_SPEED, WALK_ANIM_SPEED};
use ac_nav::motor::{self, MoveRequest, ScriptedMoveSample, ScriptedMovement};
use ac_physics::movement::{
    InterpretedMotionSink, InterpreterHost, MotionInterp, MotionSink, MovementEnv, MovementInput,
    MovementManagerHost, NoTargets, PlayerMovementController,
};
use ac_physics::{PhysicsEngine, TerrainSurface};
use ac_plugin_abi::TICK_SECONDS;
use ac_plugin_abi::navigation::{
    MoveChannel, MoveDirection, MovePace, MoveProgress, MoveReport, MoveState, MoveUnit,
    NavigationSnapshot,
};
use ac_plugin_abi::world::Position;
use glam::{Quat, Vec2, Vec3};

/// The outdoor cell the character starts in the middle of.
const CELL: u32 = 0xA9B4_0025;
/// The most ticks one pass raises.
const MOST_TICKS: u32 = 13;

/// What a plugin asked of the client in one tick.
#[derive(Debug, Clone, Default)]
pub struct Asked {
    pub stops: Vec<MoveChannel>,
    pub moves: Vec<(MoveDirection, MovePace)>,
    pub jump: Option<f32>,
}

/// The motions a character plays, by what they do to its body in a second.
#[derive(Debug, Default)]
struct Playing {
    ahead: f32,
    aside: f32,
    /// Radians, clockwise.
    turning: f32,
}

/// The character's animations, every motion played at once and in full.
struct Animations(Rc<RefCell<Playing>>);

impl InterpretedMotionSink for Animations {
    fn apply_motion(&mut self, motion: u32, speed: f32) -> bool {
        let mut playing = self.0.borrow_mut();
        match motion {
            READY => playing.ahead = 0.0,
            WALK_FORWARD => playing.ahead = WALK_ANIM_SPEED * speed,
            RUN_FORWARD => playing.ahead = RUN_ANIM_SPEED * speed,
            SIDE_STEP_RIGHT => playing.aside = SIDESTEP_ANIM_SPEED * speed,
            TURN_RIGHT => playing.turning = 1.5 * speed,
            _ => {}
        }
        true
    }

    fn stop_motion(&mut self, motion: u32) -> bool {
        let mut playing = self.0.borrow_mut();
        match motion {
            SIDE_STEP_RIGHT => playing.aside = 0.0,
            TURN_RIGHT => playing.turning = 0.0,
            _ => playing.ahead = 0.0,
        }
        true
    }

    fn stop_completely(&mut self) -> bool {
        *self.0.borrow_mut() = Playing::default();
        true
    }
}

/// The client.
pub struct BodyClient {
    engine: PhysicsEngine,
    body: PlayerMovementController,
    motor: ScriptedMovement,
    /// The player's run lock, which a move ends.
    pub auto_run: bool,
    /// The wall time of this pass, milliseconds.
    pub wall_ms: i64,
    held: f64,
    start: Vec3,
    /// Where the body last stood before it left the ground.
    pub took_off: Option<Vec3>,
    /// Where it first came down.
    pub landed: Option<Vec3>,
    /// How high it got above the start.
    pub height: f32,
}

impl BodyClient {
    pub fn new() -> Self {
        let mut table = [0.0f32; 256];
        for (height, value) in table.iter_mut().zip(0u8..=255) {
            *height = f32::from(value);
        }
        let mut engine = PhysicsEngine::new();
        engine.add_landblock(
            0xA9B4_FFFF,
            TerrainSurface::new(&[50; 81], &table, 0, 0, None),
            Vec::new(),
            Vec::new(),
            0.0,
            0.0,
        );
        let mut body = PlayerMovementController::new();
        let at = Vec3::new(108.0, 108.0, 50.0);
        body.seed_placement(&mut MovementEnv::new(&mut engine, &NoTargets), at, CELL, at);
        // As the client makes its own character: it can turn to a heading.
        body.object_mut().can_move_to = true;
        body.object_mut().cx(&NoTargets).make_move_to_manager();
        let playing = Rc::new(RefCell::new(Playing::default()));
        body.object_mut().sink = MotionSink::Custom(Box::new(Animations(Rc::clone(&playing))));
        body.attach_animation_root_motion_source(
            Box::new(move |seconds, frame| {
                let playing = playing.borrow();
                frame.origin = Vec3::new(playing.aside, playing.ahead, 0.0) * seconds;
                frame.orientation = Quat::from_rotation_z(-playing.turning * seconds);
            }),
            None,
        );
        let mut client = Self {
            engine,
            body,
            motor: ScriptedMovement::new(),
            auto_run: false,
            wall_ms: 1_000,
            held: 0.0,
            start: at,
            took_off: None,
            landed: None,
            height: 0.0,
        };
        for _ in 0..30 {
            client.step(0.033);
        }
        client.mark();
        client
    }

    /// The character has been in the world for `seconds`.
    pub fn age(&mut self, seconds: f32) {
        self.body.update(
            &mut MovementEnv::new(&mut self.engine, &NoTargets),
            seconds,
            MovementInput {
                run: true,
                ..MovementInput::default()
            },
        );
        self.mark();
    }

    /// Loads the character past what it can jump with, or unloads it.
    pub fn overburden(&mut self, loaded: bool) {
        self.body
            .set_character_burden(if loaded { 3.0 } else { 0.0 });
    }

    /// Whether the body itself charges, which it begins a pass after the
    /// client was asked.
    pub fn body_charges(&self) -> bool {
        self.body.jump_charge().is_charging
    }

    /// Ends the move over the ground.
    pub fn let_go(&mut self) {
        self.motor.stop_channel(motor::MoveChannel::Travel);
    }

    /// How far the character is from where the measuring began.
    pub fn distance(&self) -> f32 {
        (self.body.position() - self.start).truncate().length()
    }

    /// Measures from where the body stands now.
    pub fn mark(&mut self) {
        self.start = self.body.position();
        self.took_off = None;
        self.landed = None;
        self.height = 0.0;
    }

    /// How far the body went over the ground before it left it (or has gone
    /// by now, when it never did).
    pub fn ground_covered(&self) -> f32 {
        let end = self.took_off.unwrap_or_else(|| self.body.position());
        (end - self.start).truncate().length()
    }

    /// Where the jump came down, from where it left the ground.
    pub fn flight(&self) -> Vec2 {
        let from = self.took_off.expect("the body left the ground");
        (self.landed.expect("the body came down") - from).truncate()
    }

    pub fn is_airborne(&self) -> bool {
        self.body.is_airborne()
    }

    pub fn is_charging(&self) -> bool {
        self.motor.snapshot().jump_charging
    }

    pub fn jumps_begun(&self) -> i64 {
        self.motor.snapshot().jump_sequence
    }

    /// The client's own standing jump: it presses forward itself as it lets
    /// go of the charge.
    pub fn jump_leaving_at(&mut self, power: f32, pace: motor::MovePace) {
        assert!(self.motor.begin_jump(power, Some(pace)));
    }

    /// Whether the client takes a jump now.
    pub fn jump(&mut self, power: f32) -> bool {
        self.motor.begin_jump(power, None)
    }

    pub fn hold(&mut self, direction: MoveDirection, pace: MovePace) {
        self.auto_run = false;
        assert!(self.motor.begin(MoveRequest::new(
            match direction {
                MoveDirection::Forward => motor::MoveDirection::Forward,
                MoveDirection::Backward => motor::MoveDirection::Backward,
                MoveDirection::StrafeLeft => motor::MoveDirection::StrafeLeft,
                MoveDirection::StrafeRight => motor::MoveDirection::StrafeRight,
                MoveDirection::TurnLeft => motor::MoveDirection::TurnLeft,
                MoveDirection::TurnRight => motor::MoveDirection::TurnRight,
            },
            match pace {
                MovePace::Walk => motor::MovePace::Walk,
                MovePace::Run => motor::MovePace::Run,
            },
            0.0,
        )));
    }

    pub fn carry_out(&mut self, asked: &Asked) {
        for channel in &asked.stops {
            self.motor.stop_channel(match channel {
                MoveChannel::Travel => motor::MoveChannel::Travel,
                MoveChannel::Strafe => motor::MoveChannel::Strafe,
                MoveChannel::Turn => motor::MoveChannel::Turn,
            });
        }
        for (direction, pace) in &asked.moves {
            self.hold(*direction, *pace);
        }
        if let Some(power) = asked.jump {
            assert!(self.jump(power), "asked while a jump charges");
        }
    }

    /// Turns on the spot to a heading, exactly.
    pub fn face(&mut self, heading: f32) {
        self.body.request_turn_to_heading(
            &mut MovementEnv::new(&mut self.engine, &NoTargets),
            heading,
            true,
            true,
        );
        self.finish_motions();
    }

    /// Every motion begun plays out at once.
    fn finish_motions(&mut self) {
        let mut object = self.body.object_mut().cx(&NoTargets);
        while let Some(done) = object.interp().pending_motion_head() {
            MotionInterp::motion_done(&mut object, done.motion, true);
        }
    }

    pub fn heading(&self) -> f32 {
        // Yaw 0 looks east and grows anticlockwise; headings start north.
        (90.0 - self.body.yaw().to_degrees()).rem_euclid(360.0)
    }

    /// The body's part of a pass.
    fn step(&mut self, seconds: f32) {
        let keys = MovementInput {
            forward: self.auto_run,
            run: true,
            ..MovementInput::default()
        };
        let output = self.motor.advance(&ScriptedMoveSample {
            offset_from_start: self.body.position(),
            heading_degrees: self.heading(),
            time_seconds: f64::from(self.body.sim_time_seconds()),
            manual_movement_held: self.auto_run,
            ..ScriptedMoveSample::default()
        });
        let before = self.body.position();
        let was_airborne = self.body.is_airborne();
        self.body.update(
            &mut MovementEnv::new(&mut self.engine, &NoTargets),
            seconds,
            output.input.unwrap_or(keys),
        );
        self.finish_motions();
        let now = self.body.position();
        let airborne = self.body.is_airborne();
        if airborne && !was_airborne && self.took_off.is_none() {
            self.took_off = Some(before);
        }
        if was_airborne && !airborne && self.landed.is_none() {
            self.landed = Some(now);
        }
        self.height = self.height.max(now.z - self.start.z);
    }

    /// One pass of the session: the body moves, then `tick` runs once for
    /// every plugin tick due.
    pub fn pass(&mut self, seconds: f32, mut tick: impl FnMut(&mut Self, f64)) {
        self.wall_ms += (f64::from(seconds) * 1000.0).round() as i64;
        self.step(seconds);
        self.held += f64::from(seconds);
        let whole = (self.held / TICK_SECONDS) as u32;
        let due = whole.min(MOST_TICKS);
        // The client drops what a long pass owes beyond the most.
        self.held = if whole > MOST_TICKS {
            0.0
        } else {
            self.held - f64::from(due) * TICK_SECONDS
        };
        for _ in 0..due {
            tick(self, TICK_SECONDS);
        }
    }

    pub fn snapshot(&self) -> NavigationSnapshot {
        let cell = self.body.current_cell_position();
        NavigationSnapshot {
            is_available: true,
            local_object_id: 1,
            position: Position::from_cell(
                cell.obj_cell_id,
                cell.frame.origin.to_array(),
                self.heading(),
            ),
            is_moving: self.body.body_velocity().length_squared() > 0.0001,
            is_airborne: self.body.is_airborne(),
            ..NavigationSnapshot::default()
        }
    }

    pub fn report(&self) -> MoveReport {
        let moves = self.motor.snapshot();
        let progress = |channel: motor::MoveChannelSnapshot| MoveProgress {
            sequence: channel.sequence,
            state: match channel.state {
                motor::ScriptedMoveState::None => MoveState::None,
                motor::ScriptedMoveState::Moving => MoveState::Moving,
                _ => MoveState::Stopped,
            },
            unit: MoveUnit::MetersOrDegrees,
            covered: channel.covered,
            elapsed_seconds: channel.elapsed_seconds,
            ..MoveProgress::default()
        };
        MoveReport {
            travel: progress(moves.travel),
            strafe: progress(moves.strafe),
            turn: progress(moves.turn),
            jump_sequence: moves.jump_sequence,
            jump_charging: moves.jump_charging,
        }
    }
}
