//! Icons by name from the freedesktop icon themes, found the way COSMIC
//! finds them -- libcosmic asks pop-os' fork of the `freedesktop-icons`
//! crate (`ab4c57b`, the one in cosmic-comp 1.6.0), and this follows its
//! steps, so the window buttons get the very file COSMIC's own header
//! bars draw:
//!
//! - icon theme folders in `$XDG_DATA_DIRS/{icons,pixmaps}`, then
//!   `$XDG_DATA_HOME/{icons,pixmaps}`, then `~/.icons`; a folder without
//!   an `index.theme` uses the first one found under the same name
//! - in a theme, every directory section of its index with a `Size`;
//!   scalable ones first when an SVG is preferred (symbolic icons), the
//!   rest by how far their size is from the one asked for (24 at scale 1,
//!   what libcosmic asks when it gives no size)
//! - SVG before PNG before XPM, each through all directories
//! - the theme, then the themes it inherits from (one level, without
//!   hicolor), then "Cosmic", "hicolor", "gnome", "Yaru", then the icon
//!   folders themselves
//!
//! libcosmic tries all of that for the configured theme, then for
//! "Cosmic".

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The size libcosmic's lookups ask for when the icon has none.
const SIZE: i32 = 24;
const SCALE: i32 = 1;

/// COSMIC's own icon theme, always searched after the configured one.
pub const COSMIC: &str = "Cosmic";

/// The icon theme folders on this system, by theme name.
pub struct IconThemes {
    /// The folders searched for themes and loose icons, in order.
    bases: Vec<PathBuf>,
    themes: BTreeMap<String, Vec<ThemeDir>>,
}

/// One folder of a theme and the index it goes by.
#[derive(Clone, Debug)]
struct ThemeDir {
    path: PathBuf,
    index: PathBuf,
}

/// A directory section of an `index.theme`.
#[derive(Clone, Debug, PartialEq)]
struct Directory {
    name: String,
    size: i32,
    scale: i32,
    kind: Kind,
    min_size: i32,
    max_size: i32,
    threshold: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Fixed,
    Scalable,
    Threshold,
}

impl IconThemes {
    /// The themes in the standard places.
    pub fn system() -> Self {
        let home = std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
        let data_dirs = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|dirs| !dirs.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
        let data_home = std::env::var_os("XDG_DATA_HOME")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|home| home.join(".local/share")));
        let bases = data_dirs
            .split(':')
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .chain(data_home)
            .flat_map(|dir| [dir.join("icons"), dir.join("pixmaps")])
            .chain(home.map(|home| home.join(".icons")))
            .collect();
        Self::in_folders(bases)
    }

    /// The themes in `bases` (and those folders themselves for loose
    /// icons), searched in that order.
    pub fn in_folders(bases: Vec<PathBuf>) -> Self {
        let bases: Vec<PathBuf> = bases.into_iter().filter(|base| base.exists()).collect();
        // Every theme folder by name, in the order of the bases.
        let mut found: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for base in &bases {
            let Ok(entries) = std::fs::read_dir(base) else { continue };
            let mut names: Vec<_> = entries.filter_map(Result::ok).filter(|entry| entry.path().is_dir()).collect();
            names.sort_by_key(|entry| entry.file_name());
            for entry in names {
                let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
                found.entry(name).or_default().push(entry.path());
            }
        }
        let themes = found
            .into_iter()
            .filter_map(|(name, paths)| {
                // The first index under this name serves all its folders.
                let index = paths.iter().map(|path| path.join("index.theme")).find(|index| index.is_file())?;
                let dirs = paths.into_iter().map(|path| ThemeDir { path, index: index.clone() }).collect();
                Some((name, dirs))
            })
            .collect();
        Self { bases, themes }
    }

    /// The file for icon `name` from `theme`, as libcosmic would draw it:
    /// that theme, then "Cosmic". An SVG is preferred for symbolic icons.
    pub fn find(&self, name: &str, theme: &str) -> Option<PathBuf> {
        let svg = name.ends_with("-symbolic");
        let themes: &[&str] = if theme == COSMIC { &[COSMIC] } else { &[theme, COSMIC] };
        themes.iter().find_map(|theme| self.locate(name, theme, svg))
    }

    /// One lookup of the crate: `theme`, its parents, the usual fallback
    /// themes, the icon folders.
    fn locate(&self, name: &str, theme: &str, svg: bool) -> Option<PathBuf> {
        let dirs = self.themes.get(theme).or_else(|| self.themes.get("hicolor"))?;
        // Each theme folder is searched once.
        let mut searched: Vec<PathBuf> = Vec::new();
        let search = |dir: &ThemeDir, searched: &mut Vec<PathBuf>| -> Option<PathBuf> {
            if searched.contains(&dir.path) {
                return None;
            }
            searched.push(dir.path.clone());
            dir.find(name, svg)
        };
        if let Some(found) = dirs.iter().find_map(|dir| search(dir, &mut searched)) {
            return Some(found);
        }
        let mut parents_of: Vec<&Path> = Vec::new();
        for dir in dirs {
            if parents_of.contains(&dir.path.as_path()) {
                continue;
            }
            parents_of.push(&dir.path);
            for parent in dir.inherits() {
                let found = self.themes.get(&parent).and_then(|dirs| dirs.iter().find_map(|dir| search(dir, &mut searched)));
                if found.is_some() {
                    return found;
                }
            }
        }
        for fallback in [COSMIC, "hicolor", "gnome", "Yaru"] {
            let found = self.themes.get(fallback).and_then(|dirs| dirs.iter().find_map(|dir| search(dir, &mut searched)));
            if found.is_some() {
                return found;
            }
        }
        extensions(svg).into_iter().find_map(|ext| {
            self.bases.iter().map(|base| base.join(format!("{name}.{ext}"))).find(|path| path.exists())
        })
    }
}

/// The file types in the order they're looked for.
fn extensions(svg: bool) -> [&'static str; 3] {
    if svg { ["svg", "png", "xpm"] } else { ["png", "svg", "xpm"] }
}

impl ThemeDir {
    fn find(&self, name: &str, svg: bool) -> Option<PathBuf> {
        let index = std::fs::read_to_string(&self.index).ok()?;
        let dirs = closest_first(directories(&index), svg);
        extensions(svg).into_iter().find_map(|ext| {
            dirs.iter().map(|dir| self.path.join(&dir.name).join(format!("{name}.{ext}"))).find(|path| path.exists())
        })
    }

    /// The themes this one inherits from, without hicolor (that comes
    /// last anyway).
    fn inherits(&self) -> Vec<String> {
        let Ok(index) = std::fs::read_to_string(&self.index) else { return Vec::new() };
        sections(&index)
            .into_iter()
            .find(|(name, _)| name == "Icon Theme")
            .and_then(|(_, keys)| keys.into_iter().find(|(key, _)| key == "Inherits"))
            .map(|(_, parents)| {
                parents.split(',').map(str::trim).filter(|parent| !parent.is_empty() && *parent != "hicolor").map(str::to_string).collect()
            })
            .unwrap_or_default()
    }
}

/// An ini file's sections with their keys, in order.
fn sections(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut sections: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            sections.push((name.to_string(), Vec::new()));
        } else if let (Some((key, value)), Some((_, keys))) = (line.split_once('='), sections.last_mut()) {
            keys.push((key.trim().to_string(), value.trim().to_string()));
        }
    }
    sections
}

/// Every directory section of an index: all sections but "Icon Theme"
/// that have a size.
fn directories(index: &str) -> Vec<Directory> {
    sections(index)
        .into_iter()
        .filter(|(name, _)| name != "Icon Theme")
        .filter_map(|(name, keys)| {
            let number = |key: &str| keys.iter().find(|(k, _)| k == key).and_then(|(_, value)| value.parse::<i32>().ok());
            let size = number("Size")?;
            let kind = match keys.iter().find(|(k, _)| k == "Type").map(|(_, value)| value.as_bytes().first()) {
                Some(Some(b'F')) => Kind::Fixed,
                Some(Some(b'S')) => Kind::Scalable,
                _ => Kind::Threshold,
            };
            Some(Directory {
                name,
                size,
                scale: number("Scale").unwrap_or(1),
                kind,
                min_size: number("MinSize").unwrap_or(size),
                max_size: number("MaxSize").unwrap_or(size),
                threshold: number("Threshold").unwrap_or(2),
            })
        })
        .collect()
}

impl Directory {
    /// How far this directory is from icons of `size` at `scale`, as the
    /// crate measures it.
    fn distance(&self, size: i32, scale: i32) -> i32 {
        let wanted = size * scale;
        let distance = match self.kind {
            Kind::Fixed => self.size * self.scale - wanted,
            Kind::Scalable => {
                if wanted < self.min_size * self.scale {
                    self.min_size * self.scale - wanted
                } else if wanted < self.max_size * self.scale {
                    self.max_size * self.scale - wanted
                } else {
                    0
                }
            }
            Kind::Threshold => {
                if wanted < (self.size - self.threshold) * scale {
                    self.min_size * self.scale - wanted
                } else if wanted > (self.size + self.threshold) * scale {
                    wanted - self.max_size * self.scale
                } else {
                    0
                }
            }
        };
        distance.abs()
    }
}

/// The directories in the order they're searched: with `svg`, scalable
/// ones first (nearest first), then the others; an exact size before
/// everything else, as the crate sorts them.
fn closest_first(dirs: Vec<Directory>, svg: bool) -> Vec<Directory> {
    let mut dirs: Vec<(Directory, i32)> = dirs.into_iter().map(|dir| {
        let distance = dir.distance(SIZE, SCALE);
        (dir, distance)
    }).collect();
    dirs.sort_by(|(a, da), (b, db)| {
        let (a_scalable, b_scalable) = (a.kind == Kind::Scalable, b.kind == Kind::Scalable);
        if svg && (a_scalable || b_scalable) {
            if a_scalable == b_scalable { da.cmp(db) } else { b_scalable.cmp(&a_scalable) }
        } else if da == db {
            Ordering::Equal
        } else if *da == 0 {
            Ordering::Less
        } else if *db == 0 {
            Ordering::Greater
        } else if *da == SIZE * SCALE {
            Ordering::Less
        } else if *db == SIZE * SCALE {
            Ordering::Greater
        } else {
            da.cmp(db)
        }
    });
    dirs.into_iter().map(|(dir, _)| dir).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("terminaal-icons-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    const BREEZE: &str = "[Icon Theme]\nName=Breeze\nInherits=hicolor\nDirectories=actions/16,actions/24,actions/symbolic\n\n\
        [actions/16]\nSize=16\nType=Fixed\n\n[actions/24]\nSize=24\nType=Fixed\n\n\
        [actions/symbolic]\nSize=16\nMinSize=8\nMaxSize=512\nType=Scalable\n";

    #[test]
    fn reads_the_directory_sections() {
        let dirs = directories(BREEZE);
        assert_eq!(dirs.len(), 3);
        assert_eq!(dirs[0], Directory {
            name: "actions/16".into(),
            size: 16,
            scale: 1,
            kind: Kind::Fixed,
            min_size: 16,
            max_size: 16,
            threshold: 2,
        });
        assert_eq!(dirs[2].kind, Kind::Scalable);
        // A section without a size isn't a directory.
        assert!(directories("[Icon Theme]\nName=x\n\n[odd]\nType=Fixed\n").is_empty());
    }

    #[test]
    fn sorts_like_cosmic() {
        let names = |svg| closest_first(directories(BREEZE), svg).into_iter().map(|dir| dir.name).collect::<Vec<_>>();
        // SVG wanted (symbolic icons): scalable first, then the exact 24.
        assert_eq!(names(true), ["actions/symbolic", "actions/24", "actions/16"]);
        // Otherwise the exact size first, the scalable one (distance 488
        // up to its maximum) last.
        assert_eq!(names(false), ["actions/24", "actions/16", "actions/symbolic"]);
        let threshold = Directory { name: "t".into(), size: 22, scale: 1, kind: Kind::Threshold, min_size: 22, max_size: 22, threshold: 2 };
        assert_eq!(threshold.distance(24, 1), 0);
        assert_eq!(threshold.distance(16, 1), 6);
    }

    #[test]
    fn finds_icons_through_inheritance_and_fallbacks() {
        let root = temp("lookup");
        let (system, user) = (root.join("usr/icons"), root.join("home/icons"));
        write(&system.join("breeze/index.theme"), BREEZE);
        write(&system.join("breeze/actions/24/window-close-symbolic.svg"), "<svg/>");
        write(&system.join("breeze/actions/16/window-close-symbolic.svg"), "<svg/>");
        write(&system.join("breeze-dark/index.theme"), &BREEZE.replace("Inherits=hicolor", "Inherits=breeze,hicolor"));
        write(&system.join("Cosmic/index.theme"), "[Icon Theme]\nDirectories=scalable/actions\n\n[scalable/actions]\nSize=16\nType=Scalable\n");
        write(&system.join("Cosmic/scalable/actions/window-restore-symbolic.svg"), "<svg/>");
        write(&system.join("hicolor/index.theme"), "[Icon Theme]\nDirectories=\n");
        // The user's copy of breeze-dark has no index of its own.
        write(&user.join("breeze-dark/actions/24/window-minimize-symbolic.svg"), "<svg/>");
        write(&system.join("loose-symbolic.svg"), "<svg/>");
        let themes = IconThemes::in_folders(vec![system.clone(), user.clone(), root.join("missing")]);

        // Inherited from breeze, the 24 px design: what COSMIC asks for.
        assert_eq!(themes.find("window-close-symbolic", "breeze-dark"), Some(system.join("breeze/actions/24/window-close-symbolic.svg")));
        // The user's folder goes by the system's index.
        assert_eq!(
            themes.find("window-minimize-symbolic", "breeze-dark"),
            Some(user.join("breeze-dark/actions/24/window-minimize-symbolic.svg"))
        );
        // Not in breeze: COSMIC's own icons.
        assert_eq!(
            themes.find("window-restore-symbolic", "breeze-dark"),
            Some(system.join("Cosmic/scalable/actions/window-restore-symbolic.svg"))
        );
        // An unknown theme searches hicolor and the fallbacks.
        assert_eq!(
            themes.find("window-restore-symbolic", "nonexistent"),
            Some(system.join("Cosmic/scalable/actions/window-restore-symbolic.svg"))
        );
        // Loose files in the icon folders come last.
        assert_eq!(themes.find("loose-symbolic", "breeze"), Some(system.join("loose-symbolic.svg")));
        assert_eq!(themes.find("window-maximize-symbolic", "breeze"), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
