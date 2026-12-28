//! The `/vt` and `/ub` commands whose point is another slice of the
//! plugin: help, the older jump grammar, an option flipped by its plain
//! name, a route point typed in and a route moved to
//! another landblock (ported from the C#'s `MossTankPanelTests.UbCommands`).

mod common;

use ac_plugin_abi::calls;
use ac_plugin_abi::navigation::{
    MoveDirection, MovePace, MoveRequest, MoveUnit, NavigationSnapshot, NavigationStatus,
};
use ac_plugin_abi::world::Position;
use common::World;
use mosstank::MossTank;

/// `NavigationAt(heading)`.
fn navigation_at(heading: f32) -> NavigationSnapshot {
    NavigationSnapshot {
        is_available: true,
        local_object_id: 1,
        position: Position {
            cell_id: 0x0001_0001,
            heading_degrees: heading,
            is_outdoor: true,
            ..Position::default()
        },
        ..NavigationSnapshot::default()
    }
}

/// `new FakeAutomation { NavigationSnapshot = NavigationAt(heading) }`,
/// taking every movement.
fn standing(heading: f32) -> (World, MossTank) {
    let mut world = World::panel_character("Test Character");
    world.set_reply::<calls::NavigationSnapshot>(&navigation_at(heading));
    let accepted = NavigationStatus::Accepted;
    world.set_reply::<calls::NavigationJump>(&accepted);
    world.set_reply::<calls::NavigationMove>(&accepted);
    world.set_reply::<calls::NavigationSetIntent>(&accepted);
    world.set_reply::<calls::NavigationClearIntent>(&accepted);
    world.set_reply::<calls::NavigationFace>(&accepted);
    let plugin = world.enable();
    (world, plugin)
}

/// One tick, in a client pass of its own.
fn tick(world: &mut World, plugin: &mut MossTank, seconds: f64) {
    world.fake.clock.utc_unix_ms += 1;
    world.with_tank(plugin, |tank, client| tank.on_tick(client, seconds));
}

fn ub(world: &mut World, plugin: &mut MossTank, arguments: &str) {
    world.command(plugin, "ub", arguments);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: HelpForAnUnknownCommandSaysSoRatherThanPrintingEverything
#[test]
fn help_for_an_unknown_command_says_so_rather_than_printing_everything() {
    let mut world = World::panel_character("Test Character");
    let mut plugin = world.enable();
    world.clear_chat();

    world.vt(&mut plugin, "help notacommand");

    assert_eq!(
        world.chat(),
        ["[MossTank] No help found for command: notacommand"]
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: TheOlderJumpGrammarStillStrafes
/// A second word of true or false cannot be a hold time, so routes and
/// macros written against the older grammar keep working.
#[test]
fn the_older_jump_grammar_still_strafes() {
    let (mut world, mut plugin) = standing(90.0);

    world.vt(&mut plugin, "jump 90 true 800 strafeleft");
    tick(&mut world, &mut plugin, 0.1);
    tick(&mut world, &mut plugin, 0.01);

    assert_eq!(
        world.requests::<calls::NavigationMove>(),
        [MoveRequest {
            direction: MoveDirection::StrafeLeft,
            pace: MovePace::Walk,
            amount: 0.0,
            unit: MoveUnit::MetersOrDegrees,
        }]
    );
    assert_eq!(world.requests::<calls::NavigationJump>(), [0.8]);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: ToggleFlipsTheMacrosOwnOptionByItsPlainName
/// Where the two groups could both answer a name, the macro's own option
/// wins.
#[test]
fn toggle_flips_the_macros_own_option_by_its_plain_name() {
    let mut world = World::panel_character("Test Character");
    let mut plugin = world.enable();
    let before = plugin.tank().unwrap().option("EnableCombat").is_truthy();
    world.clear_chat();

    world.vt(&mut plugin, "opt toggle EnableCombat");

    assert_eq!(
        plugin.tank().unwrap().option("EnableCombat").is_truthy(),
        !before
    );
    let chat = world.chat();
    assert!(
        chat.iter()
            .any(|line| line.starts_with("[MossTank] Set option EnableCombat")),
        "{chat:?}"
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: AddNavPointTakesTheCoordinatePairOutOfTheWholeArgument
/// The north/south and east/west pair is found anywhere in the argument,
/// and the point is added at ground height.
#[test]
fn add_nav_point_takes_the_coordinate_pair_out_of_the_whole_argument() {
    for line in [
        "addnavpt 41.20S, 44.00E, 0.41Z",
        "addnavpt 41.2S 44E",
        "addnavpt 41.20S, 44.00E,",
    ] {
        let (mut world, mut plugin) = standing(0.0);

        world.vt(&mut plugin, line);
        assert_eq!(
            world.chat().last().map(String::as_str),
            Some("[MossTank] Added navigation point."),
            "{line}"
        );
        world.vt(&mut plugin, "navaf save pair-only");

        let saved: Vec<&str> = world
            .profiles
            .keys()
            .filter(|key| key.contains("pair-only"))
            .collect();
        assert_eq!(saved.len(), 1, "{line}: {saved:?}");
        let text = world.profiles.get(saved[0]).unwrap();
        assert!(text.contains("pnt 44 -41.2 0"), "{line}: {text}");
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: TranslateRouteShiftsEveryPointByTheLandblockDistance
#[test]
fn translate_route_shifts_every_point_by_the_landblock_distance() {
    let (mut world, mut plugin) = standing(0.0);
    let p = &mut plugin;
    world.vt(p, "addnavpt 10.0N, 20.0E");
    world.vt(p, "nav save eo-east");
    world.clear_chat();

    // One landblock step east is 192 m, which is 0.8 coordinates. The
    // east/west block is the top byte of the landblock id.
    ub(
        &mut world,
        p,
        "translateroute 0x00640371 eo-east.nav 0x01640371 eo-main.nav",
    );

    // Both routes are .nav files: a route saved by a bare name is one, and
    // the translation is written in the form its name asks for.
    let saved: Vec<&str> = world
        .profiles
        .keys()
        .filter(|key| key.contains("eo-main"))
        .collect();
    assert_eq!(saved, ["mosstank/navs/eo-main.nav"]);
    let text = world.profiles.get(saved[0]).unwrap();
    assert!(text.contains("\r\n20.8\r\n10\r\n0\r\n0\r\n"), "{text}");
    // A translation that worked is said only in the reference's debug
    // output, so with Plugin.Debug off nothing is printed.
    assert!(world.chat().is_empty(), "{:?}", world.chat());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: TranslateRouteRefusesToOverwriteWithoutTheForceFlag
#[test]
fn translate_route_refuses_to_overwrite_without_the_force_flag() {
    let (mut world, mut plugin) = standing(0.0);
    let p = &mut plugin;
    world.vt(p, "addnavpt 10.0N, 20.0E");
    world.vt(p, "nav save eo-east");
    world.vt(p, "nav save eo-main");
    world.clear_chat();

    ub(
        &mut world,
        p,
        "translateroute 0x00640371 eo-east.nav 0x00650371 eo-main.nav",
    );

    let chat = world.chat();
    assert!(
        chat.iter()
            .any(|line| line.starts_with("[UB] Error: VTank: Output path already exists!")),
        "{chat:?}"
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: ListGvarsWithADamagedVariableFileFailsAsOneCommand
/// The global variables live in the plugin's storage, one file each; one
/// damaged file fails the whole listing with its reason, and nothing of the
/// list is printed.
#[test]
fn list_gvars_with_a_damaged_variable_file_fails_as_one_command() {
    let mut world = World::panel_character("Test Character");
    let mut plugin = world.enable();
    world.vt(&mut plugin, "mexec setgvar[damaged,1]");
    let keys: Vec<String> = world
        .plugin_data
        .keys()
        .filter(|key| key.starts_with("expressions/global/"))
        .map(str::to_owned)
        .collect();
    assert_eq!(keys.len(), 1, "{keys:?}");
    world.vt(&mut plugin, "mexec setgvar[fine,2]");
    world.plugin_data.insert(&keys[0], "{ not json");
    world.clear_chat();

    ub(&mut world, &mut plugin, "listgvars");

    let chat = world.chat();
    assert!(
        !chat
            .iter()
            .any(|line| line == "[UB] Defined global variables:"),
        "{chat:?}"
    );
    assert!(
        chat.iter()
            .any(|line| line.starts_with("[UB] Error: Command failed: A global variable file")),
        "{chat:?}"
    );
}

/// How many walks forward the route has asked the client for.
fn forward_walks(world: &World) -> usize {
    world
        .requests::<calls::NavigationSetIntent>()
        .iter()
        .filter(|intent| intent.forward)
        .count()
}

fn navigation_locked(plugin: &MossTank) -> bool {
    plugin
        .tank()
        .expect("enabled")
        .is_action_locked(mosstank_automation::locks::ActionLockKind::Navigation)
}

// C# source: MossTankPanelTests.UbCommands.cs :: APortalUseHoldsTheRouteUntilPortalSpaceAndThenLetsItGo (on main; not yet in this branch's C# tree)
//
// The live bug: a route's chat waypoint "/ub use Gateway" followed by a
// point past the portal. The portal command said it was using the portal,
// and on the next frame the route walked off toward the point, cancelling
// the walk to the portal. The portal use holds the route still from the
// command until portal space, then lets it go. The client hands a submitted
// command back as its own event, so the test does that too.
#[test]
fn a_portal_use_holds_the_route_until_portal_space_and_then_lets_it_go() {
    use ac_plugin_abi::Event;
    use ac_plugin_abi::world::{ObjectClass, PortalTransition, WorldObject};
    use mosstank_formats::route::{
        NavigationSettings, RouteMode, RouteWaypoint, RouteWaypointType,
    };

    let mut world = World::panel_character("Test Character");
    let at = navigation_at(0.0).position;
    world.set_reply::<calls::NavigationSnapshot>(&navigation_at(0.0));
    let accepted = NavigationStatus::Accepted;
    world.set_reply::<calls::NavigationSetIntent>(&accepted);
    world.set_reply::<calls::NavigationClearIntent>(&accepted);
    world.set_reply::<calls::NavigationFace>(&accepted);
    world.set_reply::<calls::WorldObjects>(&vec![WorldObject {
        object_id: 92,
        name: "Gateway".to_owned(),
        object_class: ObjectClass::Portal,
        is_landscape: true,
        position: Some(Position {
            east_west: 5.0,
            ..at.clone()
        }),
        ..WorldObject::default()
    }]);
    let route = NavigationSettings {
        enabled: true,
        mode: RouteMode::Once,
        waypoints: vec![
            RouteWaypoint {
                kind: RouteWaypointType::ChatCommand,
                position: at.clone(),
                text: "/ub use Gateway".to_owned(),
                ..RouteWaypoint::default()
            },
            RouteWaypoint {
                kind: RouteWaypointType::Point,
                position: Position {
                    north_south: 60.0,
                    ..at.clone()
                },
                ..RouteWaypoint::default()
            },
        ],
        ..NavigationSettings::default()
    };
    let saved = mosstank_formats::nav::save(&route).unwrap();
    world.profiles.insert("mosstank/navs/Gateway.nav", &saved);
    let mut plugin = world.enable();
    world.vt(&mut plugin, "nav load Gateway");
    world.vt(&mut plugin, "opt set EnableNav true");
    world.with_tank(&mut plugin, |tank, client| {
        tank.set_macro_running(client, true);
    });

    let submitted = |world: &World| {
        world
            .requests::<calls::ChatSubmit>()
            .contains(&"/ub use Gateway".to_owned())
    };
    for _ in 0..20 {
        if submitted(&world) {
            break;
        }
        tick(&mut world, &mut plugin, 0.05);
    }
    assert!(submitted(&world));
    ub(&mut world, &mut plugin, "use Gateway");
    assert!(world.chat().contains(&"[UB] using Gateway".to_owned()));
    assert!(
        world
            .chat()
            .contains(&"[UB] Attempting to use portal: Gateway".to_owned())
    );
    let walks_before = forward_walks(&world);

    // Three seconds of frames: the portal is used, and the route does not
    // walk toward the point past it.
    for frame in 0..60 {
        tick(&mut world, &mut plugin, 0.05);
        assert_eq!(
            walks_before,
            forward_walks(&world),
            "the route walked toward the point past the portal at frame {frame}"
        );
        assert!(navigation_locked(&plugin));
    }
    assert_eq!(vec![92], world.requests::<calls::ItemsUse>());

    // On through the retry five seconds after the first try: the route is
    // still held while the second try goes out.
    for frame in 0..50 {
        tick(&mut world, &mut plugin, 0.05);
        assert_eq!(
            walks_before,
            forward_walks(&world),
            "the route walked during the retry at frame {frame}"
        );
        assert!(navigation_locked(&plugin));
    }
    assert_eq!(vec![92, 92], world.requests::<calls::ItemsUse>());

    // Portal space: the use is done and the route is let go.
    world.send(
        &mut plugin,
        Event::PortalTransition(PortalTransition {
            revision: 1,
            generation: 1,
            kind: 2,
            ..PortalTransition::default()
        }),
    );
    assert!(
        world
            .chat()
            .contains(&"[UB] portal used successfully".to_owned())
    );
    assert!(!navigation_locked(&plugin));

    for _ in 0..20 {
        tick(&mut world, &mut plugin, 0.05);
    }
    assert!(
        forward_walks(&world) > walks_before,
        "the route walks on once the portal use is done"
    );
    assert_eq!(vec![92, 92], world.requests::<calls::ItemsUse>());
}

// The owner's report (2026-11-09): a nav file's chat waypoint
// "/ub use <vendor>" did nothing, because opening a vendor was refused while
// the macro ran. It opens the vendor now, and the route is held still while
// it does, as for a portal.
#[test]
fn a_routes_ub_use_on_a_vendor_opens_it_and_holds_the_route() {
    use ac_plugin_abi::world::{ObjectClass, WorldObject};
    use mosstank_formats::route::{
        NavigationSettings, RouteMode, RouteWaypoint, RouteWaypointType,
    };

    let mut world = World::panel_character("Test Character");
    let at = navigation_at(0.0).position;
    world.set_reply::<calls::NavigationSnapshot>(&navigation_at(0.0));
    let accepted = NavigationStatus::Accepted;
    world.set_reply::<calls::NavigationSetIntent>(&accepted);
    world.set_reply::<calls::NavigationClearIntent>(&accepted);
    world.set_reply::<calls::NavigationFace>(&accepted);
    world.set_reply::<calls::WorldObjects>(&vec![WorldObject {
        object_id: 93,
        name: "Shopkeeper".to_owned(),
        object_class: ObjectClass::Vendor,
        is_landscape: true,
        position: Some(Position {
            east_west: 5.0,
            ..at.clone()
        }),
        ..WorldObject::default()
    }]);
    let route = NavigationSettings {
        enabled: true,
        mode: RouteMode::Once,
        waypoints: vec![
            RouteWaypoint {
                kind: RouteWaypointType::ChatCommand,
                position: at.clone(),
                text: "/ub use Shopkeeper".to_owned(),
                ..RouteWaypoint::default()
            },
            RouteWaypoint {
                kind: RouteWaypointType::Point,
                position: Position {
                    north_south: 60.0,
                    ..at.clone()
                },
                ..RouteWaypoint::default()
            },
        ],
        ..NavigationSettings::default()
    };
    let saved = mosstank_formats::nav::save(&route).unwrap();
    world.profiles.insert("mosstank/navs/Shop.nav", &saved);
    let mut plugin = world.enable();
    world.vt(&mut plugin, "nav load Shop");
    world.vt(&mut plugin, "opt set EnableNav true");
    world.with_tank(&mut plugin, |tank, client| {
        tank.set_macro_running(client, true);
    });

    let submitted = |world: &World| {
        world
            .requests::<calls::ChatSubmit>()
            .contains(&"/ub use Shopkeeper".to_owned())
    };
    for _ in 0..20 {
        if submitted(&world) {
            break;
        }
        tick(&mut world, &mut plugin, 0.05);
    }
    assert!(submitted(&world));
    world.clear_chat();
    ub(&mut world, &mut plugin, "use Shopkeeper");
    let chat = world.chat();
    assert!(
        chat.contains(&"[UB] using Shopkeeper".to_owned()),
        "{chat:?}"
    );
    assert!(
        !chat.iter().any(|line| line.contains("route owns")),
        "{chat:?}"
    );
    let walks_before = forward_walks(&world);

    // Three seconds of frames: the vendor is used, and the route does not
    // walk toward the point past it.
    for frame in 0..60 {
        tick(&mut world, &mut plugin, 0.05);
        assert_eq!(
            walks_before,
            forward_walks(&world),
            "the route walked toward the point past the vendor at frame {frame}"
        );
        assert!(navigation_locked(&plugin));
    }
    assert_eq!(vec![93], world.requests::<calls::ItemsUse>());
}

/// The character standing at the origin facing north, with the Gateway five
/// map units east, every movement taken.
fn beside_the_gateway() -> (World, MossTank) {
    use ac_plugin_abi::world::{ObjectClass, WorldObject};

    let (mut world, plugin) = standing(0.0);
    world.set_reply::<calls::WorldObjects>(&vec![WorldObject {
        object_id: 92,
        name: "Gateway".to_owned(),
        object_class: ObjectClass::Portal,
        is_landscape: true,
        position: Some(Position {
            east_west: 5.0,
            ..navigation_at(0.0).position
        }),
        ..WorldObject::default()
    }]);
    (world, plugin)
}

// C# source: MossTankPanelTests.UbCommands.cs :: StartingTheMacroKeepsAPortalUseHoldingTheRoute (on main; not yet in this branch's C# tree)
#[test]
fn starting_the_macro_keeps_a_portal_use_holding_the_route() {
    let (mut world, mut plugin) = beside_the_gateway();
    ub(&mut world, &mut plugin, "portal Gateway");
    tick(&mut world, &mut plugin, 0.3);
    assert_eq!(vec![92], world.requests::<calls::ItemsUse>());

    world.with_tank(&mut plugin, |tank, client| {
        tank.set_macro_running(client, true);
    });
    tick(&mut world, &mut plugin, 0.05);

    assert!(navigation_locked(&plugin));
}

// The profile set loads a step a frame (register PROF-1), and a loading
// frame returns before the UB commands' frame while the lock clock runs on;
// a portal use under way still keeps its hold and its tries through it.
#[test]
fn a_portal_use_keeps_its_hold_through_a_profile_load() {
    use mosstank_formats::route::{NavigationSettings, RouteWaypoint};

    let (mut world, mut plugin) = beside_the_gateway();
    // Another character's own route, large enough that loading it takes
    // more than one frame.
    let route = NavigationSettings {
        enabled: true,
        waypoints: (0..4000)
            .map(|index| RouteWaypoint {
                position: Position {
                    east_west: f64::from(index) / 1000.0,
                    ..navigation_at(0.0).position
                },
                ..RouteWaypoint::default()
            })
            .collect(),
        ..NavigationSettings::default()
    };
    let key = format!(
        "{}/{}",
        mosstank_stores::directory::NAV_FOLDER,
        mosstank_stores::directory::auto_character_file_name("Other", "", "af")
    );
    world
        .profiles
        .insert(&key, &mosstank_formats::af::save_nav(&route).unwrap());

    ub(&mut world, &mut plugin, "portal Gateway");
    tick(&mut world, &mut plugin, 0.3);
    tick(&mut world, &mut plugin, 4.95);
    assert_eq!(vec![92], world.requests::<calls::ItemsUse>());
    assert!(navigation_locked(&plugin));

    // The character changes, and its profile set loads over this frame,
    // which runs past the first try's hold.
    world.fake.character.as_mut().unwrap().name = "Other".to_owned();
    tick(&mut world, &mut plugin, 0.6);
    assert!(
        plugin.tank().unwrap().is_loading_profiles(),
        "the load runs over more than one frame"
    );

    assert!(navigation_locked(&plugin));
    assert_eq!(vec![92, 92], world.requests::<calls::ItemsUse>());
}
