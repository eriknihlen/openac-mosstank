//! What the profile stores do when the disk fails them: an old profile is
//! never deleted before what replaces it was written, a file that would not
//! read is not written over, and a character whose binding cannot be read
//! never saves under another's name.

use mosstank_dotnet::collections::{IgnoreCaseStringSet, OrdinalStringSet};
use mosstank_formats::meta::MetaProfile;
use mosstank_formats::route::NavigationSettings;
use mosstank_settings::model::AllSettings;
use mosstank_stores::loot_store::LootProfileStore;
use mosstank_stores::meta_store::MetaProfileStore;
use mosstank_stores::profile_store::{ProfileLoad, ProfileStore};
use mosstank_stores::recovery::sha256_hex;
use mosstank_stores::route_store::RouteProfileStore;
use mosstank_stores::storage::MemoryHost;

const WORLD: &str = "Coldeve";

fn legacy(family: &str, identity: &str) -> String {
    format!("profiles/{family}/{}.json", sha256_hex(identity))
}

fn key(host: &MemoryHost, end: &str) -> String {
    let found = host.profiles.keys().find(|key| key.ends_with(end));
    found.unwrap_or_else(|| panic!("no {end}")).to_owned()
}

const ROUTE: &str =
    r#"{ "Mode": 1, "Waypoints": [ { "Type": 0, "EastWest": 5.0, "NorthSouth": 6.0 } ] }"#;

#[test]
fn an_old_route_stays_until_its_new_file_is_written() {
    let mut host = MemoryHost::on(WORLD);
    let old = legacy("route", "char:BARRIS");
    host.plugin.insert(&old, ROUTE);
    let mut store = RouteProfileStore::new();
    store.bind_character(&mut host, Some("Barris")).unwrap();
    let file = store.current_file_name();
    host.profiles.unwritable.push(file.clone());
    let mut route = NavigationSettings::default();
    store.load_current(&mut host, &mut route, None).unwrap();
    assert!(host.plugin.contains(&old), "the only copy was deleted");

    host.profiles.unwritable.clear();
    let loaded = store.load_current(&mut host, &mut route, None).unwrap();
    assert_eq!(loaded, ProfileLoad::Loaded);
    assert!(!host.plugin.contains(&old));
    assert_eq!(route.waypoints.len(), 1);
}

#[test]
fn a_roster_keeps_the_routes_it_could_not_write() {
    let mut host = MemoryHost::on(WORLD);
    host.plugin.insert(
        "profiles/route/index.json",
        r#"{ "Names": ["One", "Two"] }"#,
    );
    let (one, two) = (legacy("route", "named:ONE"), legacy("route", "named:TWO"));
    host.plugin.insert(&one, ROUTE);
    host.plugin.insert(&two, ROUTE);
    host.profiles
        .unwritable
        .push("mosstank/navs/Two.af".to_owned());
    let mut store = RouteProfileStore::new();
    store.bind_character(&mut host, Some("Barris")).unwrap();
    store
        .load_current(&mut host, &mut NavigationSettings::default(), None)
        .unwrap();
    assert!(!host.plugin.contains(&one));
    assert!(host.plugin.contains(&two));
    let roster = host.plugin.get("profiles/route/index.json").unwrap();
    assert!(roster.contains("Two") && !roster.contains("One"));
}

#[test]
fn old_loot_and_settings_profiles_stay_until_written() {
    let mut host = MemoryHost::on(WORLD);
    let loot_key = legacy("loot", "char:BARRIS");
    let settings_key = legacy("macro", "char:BARRIS");
    host.plugin.insert(&loot_key, r#"{ "Rules": [] }"#);
    host.plugin.insert(&settings_key, "{}");

    let mut loot = LootProfileStore::new();
    loot.bind_character(&mut host, Some("Barris")).unwrap();
    let mut settings = ProfileStore::new(&mut host);
    settings.bind_character(&mut host, Some("Barris")).unwrap();
    host.profiles.unwritable.push(settings.current_file_name());
    let loot_file = {
        // The name the store gives the character's own file.
        let mut probe = MemoryHost::on(WORLD);
        let mut store = LootProfileStore::new();
        store.bind_character(&mut probe, Some("Barris")).unwrap();
        store
            .load_current(&mut probe, &mut Vec::new(), None)
            .unwrap();
        store.current_file_name()
    };
    host.profiles.unwritable.push(loot_file);

    let outcome = loot.load_current(&mut host, &mut Vec::new(), None).unwrap();
    assert_eq!(outcome, ProfileLoad::Failed);
    assert!(host.plugin.contains(&loot_key));

    let mut all = AllSettings::default();
    let (mut names, mut channels) = (OrdinalStringSet::new(), IgnoreCaseStringSet::new());
    let outcome = settings
        .load_current(&mut host, &mut all, &mut names, &mut channels)
        .unwrap();
    assert_eq!(outcome, ProfileLoad::Failed);
    assert!(host.plugin.contains(&settings_key));

    host.profiles.unwritable.clear();
    loot.bind_character(&mut host, Some("Other")).unwrap();
    loot.bind_character(&mut host, Some("Barris")).unwrap();
    let outcome = loot.load_current(&mut host, &mut Vec::new(), None).unwrap();
    assert_eq!(outcome, ProfileLoad::Loaded);
    assert!(!host.plugin.contains(&loot_key));
}

#[test]
fn a_second_characters_old_loot_profile_is_migrated_too() {
    let mut host = MemoryHost::on(WORLD);
    let second = legacy("loot", "char:SECOND");
    host.plugin.insert(&second, r#"{ "Rules": [] }"#);
    let mut store = LootProfileStore::new();
    store.bind_character(&mut host, Some("First")).unwrap();
    store
        .load_current(&mut host, &mut Vec::new(), None)
        .unwrap();
    store.bind_character(&mut host, Some("Second")).unwrap();
    let outcome = store
        .load_current(&mut host, &mut Vec::new(), None)
        .unwrap();
    assert_eq!(outcome, ProfileLoad::Loaded);
    assert!(!host.plugin.contains(&second));
}

#[test]
fn a_route_that_would_not_read_is_not_saved_over_until_cleared() {
    let mut host = MemoryHost::on(WORLD);
    let mut store = RouteProfileStore::new();
    store.bind_character(&mut host, Some("Barris")).unwrap();
    let file = store.current_file_name();
    host.profiles.insert(&file, "not a route");
    let mut route = NavigationSettings::default();
    let outcome = store.load_current(&mut host, &mut route, None).unwrap();
    assert_eq!(outcome, ProfileLoad::Failed);
    assert!(!store.save_current(&mut host, &route));
    assert!(store.save_notice().unwrap().contains("NOT saved"));
    assert_eq!(host.profiles.get(&file), Some("not a route"));
    store.clear_current(&mut host, &mut route);
    assert_ne!(host.profiles.get(&file), Some("not a route"));
}

#[test]
fn an_unreadable_binding_leaves_every_store_bound_to_nobody_and_is_tried_again() {
    let mut host = MemoryHost::on(WORLD);
    let mut loot = LootProfileStore::new();
    let mut route = RouteProfileStore::new();
    let mut meta = MetaProfileStore::new();
    let mut settings = ProfileStore::new(&mut host);
    let mut rules = Vec::new();
    for name in ["First", "Second"] {
        loot.bind_character(&mut host, Some(name)).unwrap();
        loot.select(&mut host, Some("By char")).unwrap();
        loot.load_current(&mut host, &mut rules, None).unwrap();
    }
    let binding = key(&host, "Second.cdf");
    loot.bind_character(&mut host, Some("First")).unwrap();
    loot.load_current(&mut host, &mut rules, None).unwrap();
    route.bind_character(&mut host, Some("First")).unwrap();
    meta.bind_character(&mut host, Some("First")).unwrap();
    settings.bind_character(&mut host, Some("First")).unwrap();

    host.profiles.unreadable.push(binding);
    assert!(loot.bind_character(&mut host, Some("Second")).is_err());
    assert!(route.bind_character(&mut host, Some("Second")).is_err());
    assert!(meta.bind_character(&mut host, Some("Second")).is_err());
    assert!(settings.bind_character(&mut host, Some("Second")).is_err());

    let before: Vec<String> = host.profiles.keys().map(str::to_owned).collect();
    loot.save_current(&mut host, &rules, None).unwrap();
    assert!(!route.save_current(&mut host, &NavigationSettings::default()));
    assert!(!meta.save_current(&mut host, &MetaProfile::default()));
    assert!(!settings.has_character_name());
    let after: Vec<String> = host.profiles.keys().map(str::to_owned).collect();
    assert_eq!(before, after);

    host.profiles.unreadable.clear();
    assert!(loot.bind_character(&mut host, Some("Second")).unwrap());
    assert!(route.bind_character(&mut host, Some("Second")).unwrap());
    assert!(meta.bind_character(&mut host, Some("Second")).unwrap());
    assert!(settings.bind_character(&mut host, Some("Second")).unwrap());
}

#[test]
fn a_save_or_a_new_profile_that_was_not_written_says_so() {
    let mut host = MemoryHost::on(WORLD);
    let mut route = RouteProfileStore::new();
    route.bind_character(&mut host, Some("Barris")).unwrap();
    let mut loot = LootProfileStore::new();
    loot.bind_character(&mut host, Some("Barris")).unwrap();
    host.profiles
        .unwritable
        .push("mosstank/loot/New.utl".to_owned());
    let (made, notice) = loot
        .create(&mut host, Some("New"), false, &[], None)
        .unwrap();
    assert!(!made, "{notice}");
    assert!(!loot.has_active_profile());
    host.profiles.available = false;
    assert!(!route.save_current(&mut host, &NavigationSettings::default()));
    assert!(route.save_notice().is_some());
}
