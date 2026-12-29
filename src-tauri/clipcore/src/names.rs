//! What to call a game, given what Windows knows about its window.

const KNOWN: &[(&str, &str)] = &[
    ("cs2", "Counter-Strike 2"), ("valorant-win64-shipping", "VALORANT"), ("fortniteclient-win64-shipping", "Fortnite"),
    ("r5apex", "Apex Legends"), ("r5apex_dx12", "Apex Legends"), ("overwatch", "Overwatch 2"), ("rocketleague", "Rocket League"),
    ("league of legends", "League of Legends"), ("dota2", "Dota 2"), ("gta5", "Grand Theft Auto V"), ("gta5_enhanced", "Grand Theft Auto V"),
    ("rainbowsix", "Rainbow Six Siege"), ("cod", "Call of Duty"), ("rustclient", "Rust"), ("eldenring", "Elden Ring"),
    ("javaw", "Minecraft"), ("minecraft.windows", "Minecraft"), ("robloxplayerbeta", "Roblox"), ("tslgame", "PUBG"),
    ("marvel-win64-shipping", "Marvel Rivals"), ("escapefromtarkov", "Escape from Tarkov"), ("destiny2", "Destiny 2"),
    ("deadbydaylight-win64-shipping", "Dead by Daylight"), ("witcher3", "The Witcher 3"), ("cyberpunk2077", "Cyberpunk 2077"),
];

/// A known title, else the window's own title when it reads like a name, else the tidied file name.
pub fn friendly(exe: &str, title: &str) -> String {
    let stem = exe.strip_suffix(".exe").or_else(|| exe.strip_suffix(".EXE")).unwrap_or(exe);
    let lower = stem.to_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|(k, _)| *k == lower) {
        return (*name).to_string();
    }
    let title = title.trim().trim_end_matches(['\u{2122}', '\u{ae}']).trim();
    let noisy = [" - ", " | ", " — ", "\\", "/", ":\\", "fps"].iter().any(|n| title.to_lowercase().contains(n));
    if (2..=40).contains(&title.chars().count()) && !noisy {
        return title.to_string();
    }
    ["-Win64-Shipping", "-WinGDK-Shipping", "_x64", "-x64"].iter().fold(stem.to_string(), |s, end| s.strip_suffix(end).map(str::to_string).unwrap_or(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_known_then_title_then_file() {
        assert_eq!(friendly("cs2.exe", "whatever"), "Counter-Strike 2");
        assert_eq!(friendly("hades2.exe", "Hades II"), "Hades II");
        assert_eq!(friendly("Thing-Win64-Shipping.exe", "Thing - build 1234"), "Thing");
    }
}
