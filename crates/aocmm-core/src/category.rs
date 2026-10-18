//! Guess a mod's category from its name, description and files.
//!
//! Keyword scoring: a keyword in the name counts 3, in the description 1. Ties go to
//! the category listed first. Tuned on the Age of Calamity mods on GameBanana.

use super::mods::ModContents;

pub const CATEGORIES: [&str; 11] = [
    "Performance",
    "Graphics",
    "Quality of life",
    "Gameplay",
    "Costumes",
    "Weapons",
    "Characters",
    "Enemies",
    "Audio",
    "Interface",
    "Other",
];

const KEYWORDS: [(&str, &[&str]); 10] = [
    ("Performance", &["fps", "60fps", "30fps", "framerate", "frame rate", "performance", "optimization", "optimisation", "stutter", "lag"]),
    (
        "Graphics",
        &[
            "resolution", "720p", "900p", "1080p", "1440p", "2160p", "4k", "1280x720", "1920x1080", "2560x1440", "3840x2160",
            "ultrawide", "21:9", "aspect ratio", "fxaa", "anti aliasing", "antialiasing", "lod", "lodbias", "gfx", "graphics",
            "draw distance", "shadows", "reshade", "bloom", "depth of field",
        ],
    ),
    ("Quality of life", &["no intro", "intro", "intros", "skip", "skips", "logo", "logos", "quality of life", "qol", "faster loading"]),
    (
        "Gameplay",
        &["save", "save file", "save editing", "new game", "new game+", "cheat", "cheats", "difficulty", "moveset", "gameplay", "unlock", "unlocks", "level", "damage", "balance"],
    ),
    (
        "Costumes",
        &[
            "outfit", "outfits", "costume", "costumes", "armor", "armour", "tunic", "dress", "attire", "suit", "shirt", "doublet",
            "gear", "set", "clothes", "earrings", "mask", "hood", "hat", "cape", "robe", "uniform", "hair",
        ],
    ),
    (
        "Weapons",
        &[
            "sword", "swords", "shield", "shields", "axe", "spear", "bow", "weapon", "weapons", "blade", "chainsaw", "crusher",
            "lance", "club", "hammer", "rod", "wand", "dagger", "katana", "claymore", "sheath", "dragonslayer", "boomerang",
        ],
    ),
    (
        "Characters",
        &[
            "playable", "character", "characters", "link", "zelda", "impa", "mipha", "daruk", "revali", "urbosa", "sooga", "kohga",
            "terrako", "hestu", "riju", "sidon", "teba", "yunobo", "ganondorf", "ganon", "astor", "rhoam", "summon", "ally",
        ],
    ),
    ("Enemies", &["enemy", "enemies", "boss", "bosses", "bokoblin", "bokoblins", "moblin", "moblins", "lizalfos", "hinox", "talus", "lynels", "blight", "blights"]),
    ("Audio", &["music", "sound", "sounds", "voice", "voices", "audio", "bgm", "sfx", "soundtrack"]),
    ("Interface", &["hud", "ui", "menu", "menus", "font", "fonts", "icons", "button prompts", "minimap"]),
];

/// Lowercase words separated by single spaces, padded with a space on each side so
/// `" keyword "` only matches whole words. Keeps `:` and `+` for "21:9" and "new game+".
fn normalize(text: &str) -> String {
    let cleaned: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ':' || c == '+' { c } else { ' ' })
        .collect();
    format!(" {} ", cleaned.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn count(haystack: &str, keyword: &str) -> usize {
    haystack.matches(&format!(" {keyword} ")).count()
}

pub fn guess(name: &str, description: &str, contents: Option<&ModContents>) -> String {
    let name = normalize(name);
    let desc = normalize(description);
    let mut best: Option<(&str, usize)> = None;
    for (cat, words) in KEYWORDS {
        let score: usize = words.iter().map(|w| count(&name, w) * 3 + count(&desc, w).min(3)).sum();
        if score > 0 && best.is_none_or(|(_, s)| score > s) {
            best = Some((cat, score));
        }
    }
    if let Some((cat, _)) = best {
        return cat.to_string();
    }
    // No keyword: fall back on what the mod contains.
    if let Some(c) = contents {
        let only = |prefix: &str| c.data.is_empty() && c.rdbs.is_empty() && !c.files.is_empty() && c.files.keys().all(|k| k.starts_with(prefix));
        if only("exefs/") {
            return "Performance".into();
        }
        if only("romfs/movie_logo/") {
            return "Quality of life".into();
        }
    }
    "Other".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_gamebanana_mods() {
        // (name, start of the GameBanana description, expected)
        let cases = [
            ("FPS Mods V2 (Updated 05/29/25)", "60FPS v1.3.0 v2 Adjusted the FPS mod, gameplay runs at 60FPS", "Performance"),
            ("Resolution and GFX mods", "1280x720 1920x1080 2560x1440 Improved Quality Disable FXAA", "Graphics"),
            ("21:9 Ultrawide Mod", "21:9 Aspect Ratio optimized for 3440x1440. Adjusted HUD/UI mess with minimap position", "Graphics"),
            ("Save editing and weapon swap", "Save editing + weapons swap New game + mode with a cheat engine sheet", "Gameplay"),
            ("Dark Link New Game+ : 1.3.0", "Save editing with all character Level 1 + Weapons swap New game + mode with a cheat engine sheet", "Gameplay"),
            ("ABSOLUTELY No Intro", "This mod ABSOLUTELY skips the intro logo.", "Quality of life"),
            ("No intro mod", "Basically skips the Koei Tecmo and Omega intros.", "Quality of life"),
            ("Alternate dress outfit", "Short and long hair available.", "Costumes"),
            ("Archaic tunic over Royal Guard armor", "Replaces royal guard armor with TOTK Archaic tunic.", "Costumes"),
            ("Impa - Uchiha Armor", "Madara Uchiha armor for Impa.", "Costumes"),
            ("Black and Gold Soldier's Armor", "This mod retextures the undyed Soldier's Armor set", "Costumes"),
            ("Tingle Set over Zora set", "Replaces Tingle Set over Zora set.", "Costumes"),
            ("Ancient Hero Aspect", "Replaces Dark Link Set with Ancient Hero Aspect.", "Costumes"),
            ("Majora mask over amber earrings", "Majora mask replaces amber earrings.", "Costumes"),
            ("Switch shirt over warm doublet", "Replaces warm doublet with switch shirt.", "Costumes"),
            ("Zelda Dress Normals fix", "Fixes the transparency in blue dress outfit", "Costumes"),
            ("Glowy Green Soldier Armor", "taught me how textures for G1M models in CharacterEditor work", "Costumes"),
            ("Dragonslayer over lynel crusher", "Replaces lynel crusher with Dragonslayer from Berserk series.", "Weapons"),
            ("Mighty Zonaite sword and shield", "Replaces guardian sword++ with mighty zonaite sword.", "Weapons"),
            ("Ancient chainsaw over ancient battle axe+", "Replaces ancient battle axe+ with ancient chainsaw.", "Weapons"),
            ("Invisible Hylian Shield", "This mod makes the Hylian Shield model invisible", "Weapons"),
            ("Old man lantern over double axe", "Old man lantern now replaces double axe.", "Weapons"),
            ("Playable regular guardian", "Playable, regular, BOTW style pink guardian.", "Characters"),
            ("TOTK Ganondorf over Sooga", "Replaces Sooga with TOTK Ganondorf. Some swords are replaced", "Characters"),
            ("Impa alternate summon", "Changes the Impa's summoned and ridable frog.", "Characters"),
            ("Grimlock over Ganon", "Replaces Ganon with Fall of Cybertron Grimlock.", "Characters"),
            ("Hollow Terrako", "makes terrako hollow.", "Characters"),
            ("Monochromatic Impa", "This is as monochromatic as it gets.", "Characters"),
            ("Mipha Ambient Occlusion Swap", "koei changed Mipha's ambient occlusion texture", "Characters"),
            ("Golden Red Bokoblins", "This mod retextures Red Bokoblins to look like Golden Bokoblins", "Enemies"),
            ("MK8 motorcycle over master cycle", "Replaces the master cycle with a model from Mario Kart 8.", "Other"),
        ];
        let wrong: Vec<String> = cases
            .iter()
            .filter_map(|(n, d, want)| {
                let got = guess(n, d, None);
                (got != *want).then(|| format!("{n}: got {got}, want {want}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn falls_back_on_contents() {
        let mut c = ModContents::default();
        c.files.insert("exefs/1.3.0.pchtxt".into(), Default::default());
        assert_eq!(guess("Some patch", "", Some(&c)), "Performance");
        assert_eq!(guess("Untitled", "", None), "Other");
    }
}
