//! Kills and wins, as games report them through their own official live-data feeds.
//! Nothing here reads a game's memory or hooks into it.

use std::path::PathBuf;

use serde_json::Value;

pub const CS2_EXE: &str = "cs2.exe";
pub const DOTA_EXE: &str = "dota2.exe";
pub const LEAGUE_EXE: &str = "League of Legends.exe";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Moment { Kill, Win }

/// Counter-Strike 2 and Dota 2 both post their state to us as it changes.
#[derive(Default)]
pub struct Valve {
    round_kills: Option<i64>,
    dota_kills: Option<i64>,
    won: bool,
}

impl Valve {
    /// Which game a post came from, and what just happened in it.
    pub fn read(&mut self, post: &Value) -> Option<(&'static str, Vec<Moment>)> {
        match post["provider"]["appid"].as_u64()? {
            730 => Some((CS2_EXE, self.cs2(post))),
            570 => Some((DOTA_EXE, self.dota(post))),
            _ => None,
        }
    }

    fn cs2(&mut self, post: &Value) -> Vec<Moment> {
        let mut found = Vec::new();
        let player = &post["player"];
        // After dying the feed follows teammates, whose kills are not yours.
        let mine = player["steamid"].is_string() && player["steamid"] == post["provider"]["steamid"];
        if mine {
            if let Some(kills) = player["state"]["round_kills"].as_i64() {
                if self.round_kills.is_some_and(|before| kills > before) {
                    found.push(Moment::Kill);
                }
                self.round_kills = Some(kills);
            }
        }
        let map = &post["map"];
        let over = map["phase"] == "gameover";
        if over && !self.won && mine {
            let score = |side: &str| map[side]["score"].as_i64().unwrap_or(0);
            let (us, them) = match player["team"].as_str() {
                Some("CT") => (score("team_ct"), score("team_t")),
                Some("T") => (score("team_t"), score("team_ct")),
                _ => (0, 0),
            };
            if us > them {
                found.push(Moment::Win);
            }
            self.won = true;
        } else if !over {
            self.won = false;
        }
        found
    }

    fn dota(&mut self, post: &Value) -> Vec<Moment> {
        let mut found = Vec::new();
        let player = &post["player"];
        if let Some(kills) = player["kills"].as_i64() {
            if self.dota_kills.is_some_and(|before| kills > before) {
                found.push(Moment::Kill);
            }
            self.dota_kills = Some(kills);
        }
        let winner = post["map"]["win_team"].as_str().unwrap_or("none");
        if winner == "none" {
            self.won = false;
        } else if !self.won {
            if player["team_name"].as_str() == Some(winner) {
                found.push(Moment::Win);
            }
            self.won = true;
        }
        found
    }
}

/// League of Legends answers with every event of the match so far.
#[derive(Default)]
pub struct League {
    seen: Option<i64>,
}

impl League {
    pub fn read(&mut self, events: &Value, me: &str) -> Vec<Moment> {
        // "Name#TAG" in one place is plain "Name" in another.
        let short = |name: &str| name.split('#').next().unwrap_or("").to_lowercase();
        let me = short(me);
        let list = events["Events"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        let newest = list.iter().filter_map(|e| e["EventID"].as_i64()).max().unwrap_or(-1);
        // The first answer only tells us where we are, so joining late saves nothing old.
        // A lower number means a new match has started.
        let after = match self.seen {
            Some(seen) if newest >= seen => seen,
            Some(_) => -1,
            None => newest,
        };
        self.seen = Some(newest);
        list.iter()
            .filter(|e| e["EventID"].as_i64().is_some_and(|id| id > after))
            .filter_map(|e| match e["EventName"].as_str()? {
                "ChampionKill" if !me.is_empty() && short(e["KillerName"].as_str()?) == me => Some(Moment::Kill),
                "GameEnd" if e["Result"] == "Win" => Some(Moment::Win),
                _ => None,
            })
            .collect()
    }

    pub fn reset(&mut self) {
        self.seen = None;
    }
}

/// The file that asks CS2 or Dota 2 to send its state to us.
pub fn integration_config(port: u16, token: &str) -> String {
    format!(
        "\"Clutch\"\n{{\n\t\"uri\" \"http://127.0.0.1:{port}/\"\n\t\"timeout\" \"2.0\"\n\t\"buffer\" \"0.1\"\n\t\"throttle\" \"0.1\"\n\t\"heartbeat\" \"30.0\"\n\t\"auth\" {{ \"token\" \"{token}\" }}\n\t\"data\"\n\t{{\n\t\t\"provider\" \"1\"\n\t\t\"map\" \"1\"\n\t\t\"player\" \"1\"\n\t\t\"player_id\" \"1\"\n\t\t\"player_state\" \"1\"\n\t}}\n}}\n"
    )
}

/// Every Steam library listed in `libraryfolders.vdf`.
pub fn steam_libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("\"path\"")?.trim();
            Some(PathBuf::from(rest.strip_prefix('"')?.strip_suffix('"')?.replace("\\\\", "\\")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cs(steamid: &str, kills: i64, phase: &str, ct: i64, t: i64) -> Value {
        json!({ "provider": { "appid": 730, "steamid": "1" }, "player": { "steamid": steamid, "team": "CT", "state": { "round_kills": kills } },
            "map": { "phase": phase, "team_ct": { "score": ct }, "team_t": { "score": t } } })
    }

    #[test]
    fn counts_only_your_own_kills_and_wins() {
        let mut v = Valve::default();
        assert!(v.read(&cs("1", 0, "live", 0, 0)).unwrap().1.is_empty());
        assert_eq!(v.read(&cs("1", 1, "live", 0, 0)).unwrap().1, [Moment::Kill]);
        assert!(v.read(&cs("2", 4, "live", 0, 0)).unwrap().1.is_empty(), "a teammate being watched");
        assert!(v.read(&cs("1", 1, "live", 0, 0)).unwrap().1.is_empty());
        assert!(v.read(&cs("1", 0, "live", 1, 0)).unwrap().1.is_empty(), "new round");
        assert_eq!(v.read(&cs("1", 0, "gameover", 13, 7)).unwrap().1, [Moment::Win]);
        assert!(v.read(&cs("1", 0, "gameover", 13, 7)).unwrap().1.is_empty(), "told once");
        assert!(Valve::default().read(&cs("1", 0, "gameover", 7, 13)).unwrap().1.is_empty(), "a loss");
    }

    #[test]
    fn reads_dota() {
        let post = |kills: i64, winner: &str| json!({ "provider": { "appid": 570 }, "player": { "kills": kills, "team_name": "dire" }, "map": { "win_team": winner } });
        let mut v = Valve::default();
        assert!(v.read(&post(2, "none")).unwrap().1.is_empty());
        assert_eq!(v.read(&post(3, "none")).unwrap().1, [Moment::Kill]);
        assert_eq!(v.read(&post(3, "dire")).unwrap().1, [Moment::Win]);
    }

    #[test]
    fn league_ignores_the_past_and_other_players() {
        let kill = |id: i64, who: &str| json!({ "EventID": id, "EventName": "ChampionKill", "KillerName": who });
        let mut l = League::default();
        assert!(l.read(&json!({ "Events": [kill(1, "Vec")] }), "Vec#EUW").is_empty());
        assert_eq!(l.read(&json!({ "Events": [kill(1, "Vec"), kill(2, "Other"), kill(3, "Vec")] }), "Vec#EUW"), [Moment::Kill]);
        let next = json!({ "Events": [kill(0, "Vec"), { "EventID": 1, "EventName": "GameEnd", "Result": "Win" }] });
        assert_eq!(l.read(&next, "Vec#EUW"), [Moment::Kill, Moment::Win]);
    }

    #[test]
    fn finds_steam_libraries() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\"\n\t}\n}";
        assert_eq!(steam_libraries(vdf), [PathBuf::from("C:\\Steam"), PathBuf::from("D:\\Games")]);
    }
}
