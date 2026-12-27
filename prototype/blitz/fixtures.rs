//! Fictional library for the offline renderer comparison. The covers are
//! original illustrations, embedded so the demo needs no asset server.
type Title = (&'static str, &'static str, i32, i32, &'static str);

macro_rules! cover {
    ($name:literal) => {
        concat!(
            "data:image/png;base64,",
            include_str!(concat!("assets/", $name, ".png.b64"))
        )
    };
}

pub fn titles() -> Vec<Title> {
    let skyline = cover!("skyline");
    let tide = cover!("tide");
    let orchard = cover!("orchard");
    let orbit = cover!("orbit");
    let peaks = cover!("peaks");
    let shrine = cover!("shrine");
    let dusk = cover!("dusk");
    let coast = cover!("coast");
    let garden = cover!("garden");
    let circuit = cover!("circuit");
    let snow = cover!("snow");
    let gate = cover!("gate");

    vec![
        ("Skyline Post", "CURRENT", 11, 12, skyline),
        ("After the Last Ferry", "CURRENT", 4, 13, coast),
        ("A Garden for Ghosts", "CURRENT", 7, 24, garden),
        ("Seven Days in Orbit", "CURRENT", 3, 7, orbit),
        ("The Wind Above Us", "CURRENT", 9, 12, peaks),
        ("The Thousandth Gate", "CURRENT", 15, 26, gate),
        ("City of Violet Rain", "CURRENT", 6, 12, dusk),
        ("Letters from the Tide", "CURRENT", 1, 13, tide),
        ("Autumn Almanac", "CURRENT", 18, 24, orchard),
        ("Satellite Summer", "CURRENT", 5, 10, circuit),
        ("Beyond the Snow Line", "CURRENT", 2, 12, snow),
        ("Wishkeepers", "CURRENT", 22, 25, shrine),
        ("The Amber Observatory", "COMPLETED", 1, 1, orbit),
        ("Quiet Coast", "COMPLETED", 12, 12, coast),
        ("Gate of the Dawn", "COMPLETED", 24, 24, gate),
        ("Night Bus Express", "COMPLETED", 13, 13, dusk),
        ("Paper Mountains", "COMPLETED", 6, 6, peaks),
        ("Spring in Reverse", "COMPLETED", 11, 11, garden),
        ("Lanterns of the Tide", "PLANNING", 0, 1, tide),
        ("The Clockwork Orchard", "PLANNING", 0, 12, orchard),
        ("First Snow", "PLANNING", 0, 24, snow),
        ("Across the Rooftops", "PLANNING", 0, 13, skyline),
        ("A Shrine for Strays", "PLANNING", 0, 12, shrine),
        ("Moonlit Circuit", "REPEATING", 11, 12, circuit),
        ("Daybreak Delivery", "REPEATING", 4, 12, skyline),
        ("The Hollow Peak", "PAUSED", 4, 24, peaks),
        ("Wild Plums", "PAUSED", 7, 12, orchard),
        ("Ocean Radio", "DROPPED", 2, 13, coast),
        ("A Distant Signal", "DROPPED", 1, 12, orbit),
        ("The Midnight Ferry", "UNLISTED", 0, 12, tide),
    ]
}
