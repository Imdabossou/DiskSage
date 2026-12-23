//! `--demo`: a made-up Windows home folder for screenshots and trying the app out. Nothing here
//! exists on disk, and the app refuses to delete anything while showing it.

use crate::advice;
use crate::scan::{self, ScanResult};
use crate::tree::{Kind, Node};
use std::path::PathBuf;
use std::time::Duration;

const KB: u64 = 1024;
const MB: u64 = 1024 * KB;
const GB: u64 = 1024 * MB;
const DAY: u64 = 86_400;

fn node(name: &str, kind: Kind, size: u64, modified: u64, children: Vec<Node>) -> Node {
    Node {
        name: name.into(),
        size,
        files: 0,
        modified,
        children,
        kind,
        rule: None,
        own_rule: false,
        holds_protected: false,
        incomplete: false,
        expanded: false,
    }
}

struct Gen {
    now: u64,
    seed: u64,
}

impl Gen {
    fn rand(&mut self) -> u64 {
        // xorshift: fixed seed, so every demo looks the same.
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    fn file(&mut self, name: &str, size: u64, days_ago: u64) -> Node {
        node(name, Kind::File, size, self.now - days_ago * DAY, vec![])
    }

    /// `n` files named `prefix0001.ext`… sharing about `total` bytes, changed within `days`.
    fn many(&mut self, prefix: &str, ext: &str, n: usize, total: u64, days: u64) -> Vec<Node> {
        let weights: Vec<u64> = (0..n).map(|_| 40 + self.rand() % 120).collect();
        let sum: u64 = weights.iter().sum();
        (0..n)
            .map(|i| {
                let age = self.rand() % days.max(1);
                self.file(&format!("{prefix}{:04}.{ext}", i + 1), total * weights[i] / sum, age)
            })
            .collect()
    }
}

fn dir(name: &str, children: Vec<Node>) -> Node {
    node(name, Kind::Dir, 0, 0, children)
}

fn total(n: &mut Node) {
    if n.kind == Kind::File {
        n.files = 1;
        return;
    }
    n.size = 0;
    n.files = 0;
    for c in &mut n.children {
        total(c);
        n.size += c.size;
        n.files += c.files;
        n.modified = n.modified.max(c.modified);
    }
}

pub fn build() -> ScanResult {
    let mut g = Gen { now: scan::now_secs(), seed: 0x5eed_d15c_5a9e };
    let temp = {
        let mut v = g.many("~DF", "tmp", 140, 2 * GB + 300 * MB, 400);
        v.push(dir("chrome_installer", g.many("setup", "exe", 3, 380 * MB, 90)));
        v.push(dir("NVIDIA", vec![g.file("driver-setup.log", 12 * MB, 30), g.file("installer.zip", 760 * MB, 30)]));
        v
    };
    let appdata = dir(
        "AppData",
        vec![
            dir(
                "Local",
                vec![
                    dir("Temp", temp),
                    dir(
                        "Google",
                        vec![dir(
                            "Chrome",
                            vec![dir(
                                "User Data",
                                vec![dir(
                                    "Default",
                                    vec![
                                        dir("Cache", vec![dir("Cache_Data", g.many("f_", "bin", 220, GB + 450 * MB, 20))]),
                                        dir("Code Cache", g.many("js_", "bin", 60, 310 * MB, 20)),
                                        g.file("History", 48 * MB, 0),
                                        g.file("Bookmarks", 220 * KB, 3),
                                    ],
                                )],
                            )],
                        )],
                    ),
                    dir("Microsoft", vec![dir("Windows", vec![dir("INetCache", g.many("IE", "dat", 40, 420 * MB, 200))])]),
                    dir("CrashDumps", g.many("Game.exe.", "dmp", 4, GB + 600 * MB, 120)),
                    dir(
                        "Programs",
                        vec![
                            dir("Discord", g.many("app-", "dll", 30, 520 * MB, 14)),
                            dir("Microsoft VS Code", g.many("code", "dll", 40, 610 * MB, 9)),
                        ],
                    ),
                    dir(
                        "Packages",
                        vec![
                            dir("Microsoft.WindowsTerminal", g.many("state", "dat", 6, 40 * MB, 3)),
                            dir("SpotifyAB.Spotify", vec![dir("LocalCache", g.many("cache", "file", 30, 2 * GB + 200 * MB, 10))]),
                        ],
                    ),
                    dir("D3DSCache", g.many("shader", "bin", 50, 340 * MB, 60)),
                ],
            ),
            dir(
                "Roaming",
                vec![
                    dir("Code", vec![dir("Cache", g.many("data_", "bin", 20, 180 * MB, 7)), g.file("settings.json", 4 * KB, 2)]),
                    dir("Thunderbird", vec![dir("Profiles", g.many("mail", "msf", 12, GB + 100 * MB, 1))]),
                ],
            ),
        ],
    );
    let downloads = dir(
        "Downloads",
        vec![
            g.file("ubuntu-24.04.3-desktop-amd64.iso", 6 * GB + 100 * MB, 410),
            g.file("Win11_23H2_EnglishInternational_x64.iso", 6 * GB + 600 * MB, 520),
            g.file("holiday-photos-2023.zip", 2 * GB + 300 * MB, 380),
            g.file("SteamSetup.exe", 2 * MB, 300),
            g.file("GoogleChromeSetup.exe", 10 * MB, 260),
            g.file("VSCodeUserSetup-x64.exe", 98 * MB, 90),
            g.file("Blender-4.2-windows-x64.msi", 340 * MB, 200),
            g.file("graphics-driver-552.44.exe", 690 * MB, 180),
            g.file("tax-return-2024.pdf", 2 * MB, 140),
            g.file("concert.mp4", GB + 800 * MB, 60),
        ],
    );
    let documents = dir(
        "Documents",
        vec![
            dir(
                "Projects",
                vec![
                    dir(
                        "portfolio-site",
                        vec![
                            g.file("package.json", 2 * KB, 30),
                            dir("node_modules", g.many("pkg", "js", 400, 640 * MB, 30)),
                            dir("src", g.many("page", "tsx", 30, 900 * KB, 30)),
                        ],
                    ),
                    dir(
                        "tiny-game",
                        vec![
                            g.file("Cargo.toml", KB, 12),
                            dir("target", vec![dir("debug", g.many("game-", "rlib", 160, 3 * GB + 400 * MB, 12))]),
                            dir("src", g.many("mod", "rs", 14, 300 * KB, 12)),
                        ],
                    ),
                ],
            ),
            dir("Virtual Machines", vec![g.file("Windows Test.vhdx", 21 * GB, 240)]),
            dir("Outlook Files", vec![g.file("archive.pst", 3 * GB + 200 * MB, 2)]),
            g.file("CV.docx", 80 * KB, 70),
            g.file("Budget.xlsx", 210 * KB, 5),
        ],
    );
    let pictures = dir(
        "Pictures",
        vec![
            dir("2023", g.many("IMG_", "jpg", 900, 5 * GB + 200 * MB, 700)),
            dir("2024", g.many("IMG_", "jpg", 1100, 6 * GB + 700 * MB, 360)),
            dir("Screenshots", g.many("Screenshot ", "png", 120, 410 * MB, 300)),
        ],
    );
    let videos =
        dir("Videos", vec![g.file("Wedding (full).mp4", 14 * GB, 900), dir("Captures", g.many("Gameplay ", "mp4", 9, 7 * GB + 300 * MB, 200))]);
    let music = dir("Music", g.many("Track ", "flac", 320, 9 * GB + 100 * MB, 1500));
    let onedrive = dir(
        "OneDrive",
        vec![dir("Documents", g.many("Shared doc ", "docx", 60, 300 * MB, 90)), dir("Pictures", g.many("Camera Roll ", "jpg", 400, 3 * GB, 400))],
    );
    let desktop = dir("Desktop", vec![g.file("notes.txt", 3 * KB, 1), g.file("Game.lnk", 2 * KB, 30)]);
    let saved = dir("Saved Games", g.many("save", "sav", 20, 120 * MB, 30));

    let mut root = dir("C:\\Users\\Alex", vec![appdata, downloads, documents, pictures, videos, music, onedrive, desktop, saved]);
    total(&mut root);
    root.sort();
    root.expanded = true;
    let mut r = ScanResult {
        root_path: PathBuf::from("C:\\Users\\Alex"),
        real_path: PathBuf::from("C:\\Users\\Alex"),
        os: advice::WIN,
        demo: true,
        root,
        elapsed: Duration::from_millis(1840),
        errors: 0,
        cancelled: false,
        suggestions: vec![],
        largest: vec![],
        types: vec![],
    };
    scan::analyse(&mut r);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_shows_every_kind_of_advice() {
        let r = build();
        assert!(r.root.size > 100 * GB);
        let titles: Vec<&str> = r.suggestions.iter().map(|s| advice::rule(s.rule).title).collect();
        for want in ["Your temporary files", "Rust build output", "Node.js packages", "Program crash dumps", "Cache"] {
            assert!(titles.contains(&want), "{want} missing from {titles:?}");
        }
        let temp = r.root.children.iter().position(|c| &*c.name == "AppData").unwrap();
        let mut zip = None;
        for (p, _) in &r.largest {
            let n = r.root.get(p).unwrap();
            if &*n.name == "installer.zip" && p[0] == temp as u32 {
                zip = Some(n.level());
            }
        }
        assert_eq!(zip, Some(advice::Level::Safe), "a zip inside Temp is still temporary");
        let pst = r.largest.iter().map(|(p, _)| r.root.get(p).unwrap()).find(|n| &*n.name == "archive.pst").unwrap();
        assert_eq!(pst.level(), advice::Level::Keep);
    }
}
