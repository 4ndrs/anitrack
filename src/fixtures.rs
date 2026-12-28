//! Offline fixture shared by the headless tests and opt-in desktop demo.
//! All titles, notes, studios and illustrations are fictional.
use crate::storage::Entry;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
struct Cover {
    png: &'static [u8],
    rgb: u32,
}

macro_rules! cover {
    ($name:literal, $rgb:literal) => {
        Cover {
            png: include_bytes!(concat!("../tests/fixtures/covers/", $name, ".png")),
            rgb: $rgb,
        }
    };
}

const STUDIOS: [&str; 4] = ["Sky Finch", "Reef Light", "Studio Hazelnut", "Ink & Iris"];

fn genres(title: &str) -> &'static str {
    match title {
        "Seven Days in Orbit" | "Satellite Summer" | "A Distant Signal" => "Sci-Fi · Adventure",
        "A Garden for Ghosts"
        | "The Thousandth Gate"
        | "Wishkeepers"
        | "A Shrine for Strays"
        | "Paper Mountains"
        | "Gate of the Dawn"
        | "The Clockwork Orchard" => "Fantasy · Adventure",
        "The Wind Above Us"
        | "Beyond the Snow Line"
        | "Moonlit Circuit"
        | "Across the Rooftops"
        | "First Snow" => "Sports · Drama",
        "Skyline Post" | "Daybreak Delivery" => "Adventure · Slice of Life",
        "After the Last Ferry" | "Wild Plums" | "Quiet Coast" | "The Amber Observatory" => {
            "Slice of Life · Drama"
        }
        _ => "Mystery · Supernatural",
    }
}

type Title = (&'static str, &'static str, i32, i32, Cover, &'static str);

fn titles() -> Vec<Title> {
    let skyline = cover!("skyline", 0x64b8ee);
    let coast = cover!("coast", 0x43c6cb);
    let garden = cover!("garden", 0x70cf93);
    let orbit = cover!("orbit", 0xc79bea);
    let peaks = cover!("peaks", 0xf6af83);
    let gate = cover!("gate", 0xf38872);
    let dusk = cover!("dusk", 0xc48ded);
    let tide = cover!("tide", 0x62d5e0);
    let orchard = cover!("orchard", 0xf6a857);
    let circuit = cover!("circuit", 0xf78bad);
    let snow = cover!("snow", 0x91c8ff);
    let shrine = cover!("shrine", 0xed816a);

    vec![
        (
            "Skyline Post",
            "CURRENT",
            11,
            12,
            skyline,
            "An apprentice courier carries letters between the towers of a city above the clouds.",
        ),
        (
            "After the Last Ferry",
            "CURRENT",
            4,
            13,
            coast,
            "Two strangers miss the last boat and spend the night exploring a deserted island.",
        ),
        (
            "A Garden for Ghosts",
            "CURRENT",
            7,
            24,
            garden,
            "A young gardener discovers that the flowers behind her school bloom for ghosts.",
        ),
        (
            "Seven Days in Orbit",
            "CURRENT",
            3,
            7,
            orbit,
            "A trainee astronaut has one week to repair a tiny station and find a way home.",
        ),
        (
            "The Wind Above Us",
            "CURRENT",
            9,
            12,
            peaks,
            "Three friends chase an elusive wind across the mountains in a handmade glider.",
        ),
        (
            "The Thousandth Gate",
            "CURRENT",
            15,
            26,
            gate,
            "A shrine keeper sets out to close a gateway that opens onto another century.",
        ),
        (
            "City of Violet Rain",
            "CURRENT",
            6,
            12,
            dusk,
            "A street photographer follows a trail of violet reflections through the city.",
        ),
        (
            "Letters from the Tide",
            "CURRENT",
            1,
            13,
            tide,
            "The tide brings home messages from a fishing village that disappeared long ago.",
        ),
        (
            "Autumn Almanac",
            "CURRENT",
            18,
            24,
            orchard,
            "Two siblings inherit a notebook predicting the last harvest of their village.",
        ),
        (
            "Satellite Summer",
            "CURRENT",
            5,
            10,
            circuit,
            "A summer radio club picks up a signal from a satellite lost decades ago.",
        ),
        (
            "Beyond the Snow Line",
            "CURRENT",
            2,
            12,
            snow,
            "A rookie rescue team faces its first winter high in the northern mountains.",
        ),
        (
            "Wishkeepers",
            "CURRENT",
            22,
            25,
            shrine,
            "At a quiet hillside shrine, wishes take the form of small, mischievous spirits.",
        ),
        (
            "The Amber Observatory",
            "COMPLETED",
            1,
            1,
            orbit,
            "An astronomer spends one final night in an observatory scheduled for demolition.",
        ),
        (
            "Quiet Coast",
            "COMPLETED",
            12,
            12,
            coast,
            "An illustrator returns to the seaside town where her grandmother ran a bookshop.",
        ),
        (
            "Gate of the Dawn",
            "COMPLETED",
            24,
            24,
            gate,
            "Two temple guardians race to return the sun to a valley trapped in twilight.",
        ),
        (
            "Night Bus Express",
            "COMPLETED",
            13,
            13,
            dusk,
            "The last bus across town picks up passengers from different points in time.",
        ),
        (
            "Paper Mountains",
            "COMPLETED",
            6,
            6,
            peaks,
            "A paper artist folds a trail through a mountain range drawn by her father.",
        ),
        (
            "Spring in Reverse",
            "COMPLETED",
            11,
            11,
            garden,
            "A florist wakes up each morning one day closer to the beginning of spring.",
        ),
        (
            "Lanterns of the Tide",
            "PLANNING",
            0,
            1,
            tide,
            "A child follows floating lanterns to a festival beneath the waves.",
        ),
        (
            "The Clockwork Orchard",
            "PLANNING",
            0,
            12,
            orchard,
            "A watchmaker builds an orchard that keeps time with the changing seasons.",
        ),
        (
            "First Snow",
            "PLANNING",
            0,
            24,
            snow,
            "The first snowfall reunites old teammates on a disused ski slope.",
        ),
        (
            "Across the Rooftops",
            "PLANNING",
            0,
            13,
            skyline,
            "A rooftop relay brings together rival schools on the last day of summer.",
        ),
        (
            "A Shrine for Strays",
            "PLANNING",
            0,
            12,
            shrine,
            "A runaway cat leads a weary traveler to a shrine full of lost animals.",
        ),
        (
            "Moonlit Circuit",
            "REPEATING",
            11,
            12,
            circuit,
            "Amateur riders compete on a winding road lit only by the full moon.",
        ),
        (
            "Daybreak Delivery",
            "REPEATING",
            4,
            12,
            skyline,
            "A bicycle courier learns the secrets of a city before its residents wake up.",
        ),
        (
            "The Hollow Peak",
            "PAUSED",
            4,
            24,
            peaks,
            "A climbing expedition hears a second set of footsteps inside a mountain.",
        ),
        (
            "Wild Plums",
            "PAUSED",
            7,
            12,
            orchard,
            "Old friends meet at harvest time to decide the future of a family farm.",
        ),
        (
            "Ocean Radio",
            "DROPPED",
            2,
            13,
            coast,
            "A coastal radio host starts receiving requests from ships beyond the horizon.",
        ),
        (
            "A Distant Signal",
            "DROPPED",
            1,
            12,
            orbit,
            "An engineer aboard a drifting station tries to trace a familiar voice.",
        ),
        (
            "The Midnight Ferry",
            "UNLISTED",
            0,
            12,
            tide,
            "At midnight, a ferry arrives at an abandoned pier. Its only passenger holds a ticket dated thirty years in the future.",
        ),
    ]
}

pub fn library() -> Vec<(Entry, Value)> {
    titles()
        .into_iter()
        .enumerate()
        .map(
            |(index, (title, status, progress, total, cover, synopsis))| {
                let id = (index + 1) as i32;
                let details = json!({
                    "id": id, "title": {"romaji": title},
                    "coverImage": {"color": format!("#{:06x}", cover.rgb)},
                    "episodes": total, "description": synopsis,
                    "seasonYear": 2025 - id % 8, "season": "FALL",
                    "format": if total == 1 { "MOVIE" } else { "TV" },
                    "status": "FINISHED", "averageScore": 88 - (id * 7 % 23),
                    "genres": genres(title).split(" · ").collect::<Vec<_>>(),
                    "studios": {"nodes": [{"name": STUDIOS[index % STUDIOS.len()]}]}
                });
                let mut fields = json!({"repeat": 0, "scoreRaw": 0, "notes": ""});
                if progress > 0 {
                    fields["startedAt"] = json!({"year": 2025,"month": 9,"day": 7});
                }
                if status == "COMPLETED" {
                    fields["completedAt"] = json!({"year": 2025,"month": 9,"day": 21});
                    fields["scoreRaw"] = json!(85);
                    fields["notes"] = json!("Watch again on a rainy weekend.");
                }
                let entry = Entry {
                    id,
                    title: title.into(),
                    status: status.into(),
                    progress,
                    episodes: Some(total),
                    cover_url: None,
                    cover_data: Some(format!(
                        "data:image/png;base64,{}",
                        STANDARD.encode(cover.png)
                    )),
                    details: details.to_string(),
                };
                (entry, fields)
            },
        )
        .collect()
}
