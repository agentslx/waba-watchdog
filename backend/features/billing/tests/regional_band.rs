//! Regional Band rules (Seam 2): which band a Workspace's monitored Phone
//! Numbers give, what each band sells, and which bands are sold at all.

use billing::domain::entities::regional_band::{
    Band, band_for, band_of_country, band_price, offered,
};
use billing::domain::entities::subscription::Cycle;
use billing::domain::usecases::price_band::sold_bands;
use shared_entities::entitlements::PlanId;

fn countries(list: &[&str]) -> Vec<String> {
    list.iter().map(|c| (*c).to_owned()).collect()
}

#[test]
fn a_country_maps_to_its_band_and_unlisted_countries_to_a() {
    assert_eq!(band_of_country("US"), Band::A);
    assert_eq!(band_of_country("BR"), Band::B);
    assert_eq!(band_of_country("IN"), Band::C);
    assert_eq!(band_of_country("in"), Band::C, "case-insensitive");
    assert_eq!(band_of_country("XK"), Band::A, "not listed");
    assert_eq!(band_of_country(""), Band::A);
}

#[test]
fn no_monitored_number_means_list_prices() {
    assert_eq!(band_for(&[], 0), Band::A);
}

#[test]
fn numbers_in_one_band_get_that_band() {
    assert_eq!(band_for(&countries(&["IN", "ID"]), 0), Band::C);
    assert_eq!(band_for(&countries(&["MX"]), 0), Band::B);
}

#[test]
fn mixed_bands_take_the_smallest_discount() {
    // Adding a cheaper-country number never lowers the price.
    assert_eq!(band_for(&countries(&["US", "IN"]), 0), Band::A);
    assert_eq!(band_for(&countries(&["BR", "IN", "VN"]), 0), Band::B);
}

#[test]
fn a_number_without_a_known_country_counts_as_band_a() {
    assert_eq!(band_for(&countries(&["IN"]), 1), Band::A);
    assert_eq!(band_for(&[], 2), Band::A);
}

#[test]
fn bands_take_30_and_50_percent_off_in_whole_dollars() {
    let pro = |b| band_price(PlanId::Pro, b).unwrap();
    assert_eq!((pro(Band::A).monthly, pro(Band::A).annual), (Some(49), 490));
    assert_eq!((pro(Band::B).monthly, pro(Band::B).annual), (Some(34), 340));
    assert_eq!((pro(Band::C).monthly, pro(Band::C).annual), (Some(25), 250));
    let agency = band_price(PlanId::Agency, Band::C).unwrap();
    assert_eq!(agency.extra_waba_monthly, Some(5));
    assert_eq!(agency.bulk_waba_monthly, Some(3));
    assert!(band_price(PlanId::Free, Band::A).is_none());
    assert!(band_price(PlanId::Scale, Band::B).is_none());
}

#[test]
fn no_monthly_price_under_15_dollars_so_discounted_starter_is_annual_only() {
    assert!(offered(PlanId::Starter, Cycle::Monthly, Band::A));
    assert!(!offered(PlanId::Starter, Cycle::Monthly, Band::B));
    assert!(!offered(PlanId::Starter, Cycle::Monthly, Band::C));
    assert!(offered(PlanId::Starter, Cycle::Annual, Band::C));
    assert!(offered(PlanId::Pro, Cycle::Monthly, Band::C));
    assert!(offered(PlanId::Agency, Cycle::Monthly, Band::C));
    assert!(!offered(PlanId::Free, Cycle::Monthly, Band::A), "not sold");
    assert!(!offered(PlanId::Enterprise, Cycle::Annual, Band::A));
}

#[test]
fn a_band_is_sold_only_when_the_provider_has_every_price_it_sells() {
    // Everything configured.
    assert_eq!(sold_bands(|_, _, _| true), vec![Band::A, Band::B, Band::C]);
    // Band C lacks Agency annual: C is not sold, list prices apply there.
    let no_c_agency = |p, c, b| !(b == Band::C && p == PlanId::Agency && c == Cycle::Annual);
    assert_eq!(sold_bands(no_c_agency), vec![Band::A, Band::B]);
    // A missing Starter monthly in B is fine: B never sells it.
    let no_b_starter_monthly =
        |p, c, b| !(b == Band::B && p == PlanId::Starter && c == Cycle::Monthly);
    assert_eq!(
        sold_bands(no_b_starter_monthly),
        vec![Band::A, Band::B, Band::C]
    );
    // List prices are always sold.
    assert_eq!(sold_bands(|_, _, b| b == Band::A), vec![Band::A]);
}
