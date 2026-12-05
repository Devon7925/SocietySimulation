//! The founded town's budget (`society::budget`) as an oracle: whatever the simulation does, a town whose land,
//! stations and hands cannot feed it is the world's or the founding's fault, not the people's.
use society::types::Settings;
use society::worldgen;

/// Every town over several seeds can feed itself at full use of the lines it was founded with, given that it
/// keeps its seasonal crops from their good seasons for their lean ones (with what perishes on the way lost).
#[test]
fn founded_towns_can_feed_themselves_with_keeping() {
    let mut bad = Vec::new();
    for seed in 1..=8u64 {
        let w = worldgen::generate(seed, &Settings { population: 600, ..Settings::default() });
        let b = society::budget::reckon(&w);
        assert!(b.drain > 0.0, "seed {seed}: no sustenance drained");
        let kept = b.founded.kept / b.drain;
        println!("seed {seed}: kept at the source {kept:.2}x the drain; eating each day's making {:.2}, keeping the dishes {:.2}", b.founded.fed_bare, b.founded.fed_stored);
        if kept < 0.9 { bad.push(format!("seed {seed}: the founded lines feed {kept:.2}x the drain even with the crops kept")); }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The land renews in proportion to the ground that holds it, enough that a town's land, living on what comes
/// back alone (the founding's deposits spent), feeds a town of its founded size with ordinary farming: the
/// founded lines at full use, the crops kept from their good seasons for their lean ones.
#[test]
fn founded_land_feeds_the_town_on_its_renewal_alone() {
    let mut bad = Vec::new();
    for seed in 1..=8u64 {
        let w = worldgen::generate(seed, &Settings { population: 600, ..Settings::default() });
        let b = society::budget::reckon(&w);
        let renewal = b.sustained.kept / b.drain;
        let founded = b.founded.kept / b.drain;
        println!("seed {seed}: on renewal alone {renewal:.2}x the drain (with the founding's deposits {founded:.2}x)");
        if renewal < 1.0 { bad.push(format!("seed {seed}: on what it renews the land feeds {renewal:.2}x the drain")); }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
