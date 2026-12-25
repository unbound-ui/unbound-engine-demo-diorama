//! Pure-CPU unit tests covering movement, stair climbing, push-box plate puzzle,
//! moving platform carry, NavMesh patrol, victory flow, and dual-run determinism.

use super::*;

fn run_ticks(sim: &mut DioramaSimulation, ticks: u32, input: DioramaInput) {
    for i in 0..ticks {
        let step_in = DioramaInput {
            jump_pressed: i == 0 && input.jump_pressed,
            ..input
        };
        sim.step_fixed_tick(&step_in);
    }
}

#[test]
fn hero_moves_and_jumps_with_kcc_physics() {
    let mut sim = DioramaSimulation::new_playing(DioramaConfig::default());
    let start = sim.hero_position();

    // Move north (-Z) for 30 ticks.
    run_ticks(
        &mut sim,
        30,
        DioramaInput {
            move_axis: Vec2::new(0.0, -1.0),
            ..DioramaInput::default()
        },
    );
    let after_move = sim.hero_position();
    assert!(
        after_move.z < start.z - 1.5,
        "hero should move north (-Z), start={start:?}, after={after_move:?}"
    );

    // Jump and observe apex above starting Y.
    let mut max_y = after_move.y;
    for i in 0..45 {
        sim.step_fixed_tick(&DioramaInput {
            jump_pressed: i == 0,
            ..DioramaInput::default()
        });
        let y = sim.hero_position().y;
        if y > max_y {
            max_y = y;
        }
    }
    assert!(
        max_y > after_move.y + 0.6,
        "hero jump should reach apex well above floor, base={}, max_y={max_y}",
        after_move.y
    );
}

#[test]
fn hero_climbs_six_step_staircase_to_terrace() {
    let mut sim =
        DioramaSimulation::new_playing_at(DioramaConfig::default(), Vec3::new(2.4, 0.92, 3.5));
    // Settle onto ground before climbing.
    run_ticks(&mut sim, 6, DioramaInput::default());
    let start_y = sim.hero_position().y;

    // Walk east (+X) up all 6 steps onto the terrace (Y = 1.50m).
    run_ticks(
        &mut sim,
        90,
        DioramaInput {
            move_axis: Vec2::new(1.0, 0.0),
            ..DioramaInput::default()
        },
    );
    let end_pos = sim.hero_position();
    assert!(
        end_pos.y - start_y >= 1.35,
        "hero should climb 1.50m 6-step staircase, start_y={start_y}, end={end_pos:?}"
    );
}

#[test]
fn pushing_crate_onto_plate_opens_gate_and_reaches_victory() {
    // Spawn hero directly behind the 20kg crate at (-3.2, 0.95, 4.3) and push north (-Z).
    let mut sim = DioramaSimulation::new_playing_at(
        DioramaConfig::default(),
        Vec3::new(CRATE_SPAWN.x, 0.95, CRATE_SPAWN.z + 1.1),
    );
    assert!(!sim.is_plate_activated());
    assert!(!sim.is_gate_opened());
    run_ticks(&mut sim, 4, DioramaInput::default());

    let crate_start_z = sim.crate_position().z;
    // Push the crate north until it rests on the pressure plate (stop before overshooting).
    for _ in 0..160 {
        if sim.crate_position().z <= PLATE_POS.z + 0.2 {
            break;
        }
        sim.step_fixed_tick(&DioramaInput {
            move_axis: Vec2::new(0.0, -1.0),
            ..DioramaInput::default()
        });
    }
    // Let the crate settle on the plate.
    run_ticks(&mut sim, 15, DioramaInput::default());

    let crate_after = sim.crate_position();
    assert!(
        crate_after.z < crate_start_z - 2.0,
        "20kg crate should be displaced north, start_z={crate_start_z}, after={crate_after:?}"
    );
    let crate_to_plate =
        Vec2::new(crate_after.x - PLATE_POS.x, crate_after.z - PLATE_POS.z).length();
    assert!(
        crate_to_plate <= PLATE_RADIUS,
        "crate should rest on the pressure plate (crate={crate_after:?}, plate={PLATE_POS:?}, dist={crate_to_plate})"
    );
    assert!(
        sim.is_plate_activated(),
        "crate on plate should activate pressure plate (crate={crate_after:?}, plate={PLATE_POS:?})"
    );

    // Wait for the kinematic stone gate to lift open while the crate holds the plate.
    run_ticks(&mut sim, 90, DioramaInput::default());
    assert!(
        sim.is_gate_opened(),
        "stone gate should open once plate is held down"
    );

    // Walk east toward gate centerline (X = 0) and then north through the open gate to sanctuary.
    for _ in 0..90 {
        if sim.hero_position().x >= -0.15 {
            break;
        }
        sim.step_fixed_tick(&DioramaInput {
            move_axis: Vec2::new(1.0, 0.0),
            ..DioramaInput::default()
        });
    }
    run_ticks(
        &mut sim,
        150,
        DioramaInput {
            move_axis: Vec2::new(0.0, -1.0),
            ..DioramaInput::default()
        },
    );
    assert_eq!(
        sim.phase(),
        GamePhase::Victory,
        "crossing open gate to sanctuary should trigger Victory (hero={:?})",
        sim.hero_position()
    );

    // Resetting level restores clean initial state.
    sim.apply_action(UiAction::ResetLevel);
    assert_eq!(sim.phase(), GamePhase::Playing);
    assert_eq!(sim.sim_ticks(), 0);
    assert!(!sim.is_plate_activated());
    assert!(!sim.is_gate_opened());
}

#[test]
fn moving_platform_carries_hero_and_nav_guard_patrols() {
    let plat_init_x = deterministic_platform_x(0);
    // Spawn hero atop the moving platform (top surface Y = 1.50m -> capsule center Y ~ 2.40m).
    let mut sim = DioramaSimulation::new_playing_at(
        DioramaConfig::default(),
        Vec3::new(plat_init_x, 2.40, PLATFORM_Z),
    );
    let plat_start = sim.moving_platform_position();
    let guard_start = sim.guard_position();
    run_ticks(&mut sim, 60, DioramaInput::default());

    let hero_after = sim.hero_position();
    let plat_after = sim.moving_platform_position();
    assert!(
        plat_after.x > plat_start.x + 1.0,
        "moving platform should translate along +X"
    );
    assert!(
        (hero_after.x - plat_after.x).abs() < 0.6,
        "hero should be carried by moving platform, hero={hero_after:?}, plat={plat_after:?}"
    );
    assert!(
        sim.hud_snapshot().platform_carry_ticks >= 20,
        "expected platform carry ticks >= 20, got {}",
        sim.hud_snapshot().platform_carry_ticks
    );

    let guard_after = sim.guard_position();
    assert!(
        guard_after.distance(guard_start) > 0.5,
        "NavMesh patrol guardian should move along waypoints, start={guard_start:?}, after={guard_after:?}"
    );
}

#[test]
fn dual_run_simulation_is_bit_exact_deterministic() {
    let scripted_input = |tick: u32| -> DioramaInput {
        match tick {
            0..=40 => DioramaInput {
                move_axis: Vec2::new(-0.6, -0.8),
                jump_pressed: tick == 15,
                ..DioramaInput::default()
            },
            41..=120 => DioramaInput {
                move_axis: Vec2::new(0.0, -1.0),
                ..DioramaInput::default()
            },
            121..=180 => DioramaInput {
                move_axis: Vec2::new(1.0, 0.0),
                jump_pressed: tick == 140,
                ..DioramaInput::default()
            },
            _ => DioramaInput::default(),
        }
    };

    let mut sim_a = DioramaSimulation::new_playing(DioramaConfig::default());
    let mut sim_b = DioramaSimulation::new_playing(DioramaConfig::default());

    for tick in 0..240 {
        let input = scripted_input(tick);
        sim_a.step_fixed_tick(&input);
        sim_b.step_fixed_tick(&input);
        assert_eq!(
            sim_a.compute_state_hash(),
            sim_b.compute_state_hash(),
            "dual-run state hash diverged at tick {tick}"
        );
    }

    assert_eq!(sim_a.hero_position(), sim_b.hero_position());
    assert_eq!(sim_a.crate_position(), sim_b.crate_position());
    assert_eq!(sim_a.guard_position(), sim_b.guard_position());
}
