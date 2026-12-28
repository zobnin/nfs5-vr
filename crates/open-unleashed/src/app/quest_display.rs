//! Device-wide video settings are independent of the driver's saves and of
//! the desktop window mode. Resolutions are always pixels per eye.
use crate::*;
use nfs_renderer::{QuestDisplay, QuestModes};

fn file() -> std::path::PathBuf {
    nfs_assets::platform::data_dir().join("quest-display.json")
}

fn parse(data: &[u8]) -> Option<QuestDisplay> {
    let v: serde_json::Value = serde_json::from_slice(data).ok()?;
    Some(QuestDisplay {
        size: serde_json::from_value(v["eye"].clone()).unwrap_or_default(),
        hz: serde_json::from_value(v["hz"].clone()).unwrap_or_default(),
        fps: v["fps"].as_bool().unwrap_or(false),
    })
}

pub(super) fn load() -> QuestDisplay {
    if !nfs_renderer::quest_active() {
        return QuestDisplay::default();
    }
    std::fs::read(file()).ok().and_then(|v| parse(&v)).unwrap_or_default()
}

fn save(value: QuestDisplay) -> std::io::Result<()> {
    let path = file();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::json!({"eye":value.size,"hz":value.hz,"fps":value.fps});
    std::fs::write(&tmp, serde_json::to_vec(&data)?)?;
    std::fs::rename(tmp, path)
}

impl App {
    fn quest_modes(&self) -> Option<&QuestModes> {
        #[cfg(target_os = "android")]
        return self.renderer.as_ref()?.quest_modes();
        #[cfg(not(target_os = "android"))]
        {
            static PREVIEW: std::sync::OnceLock<QuestModes> = std::sync::OnceLock::new();
            Some(PREVIEW.get_or_init(|| QuestModes::new("Quest 3", (1680, 1760), (4096, 4096), &[72., 80., 90., 120.])))
        }
    }

    pub(crate) fn quest_display_rows(&self, key: &str) -> Option<(Vec<String>, usize)> {
        if !matches!(key, "Graphics.Resolutions" | "Quest.Refresh" | "Quest.FPS") || !nfs_renderer::quest_active() {
            return None;
        }
        let modes = self.quest_modes()?;
        let current = modes.resolve(self.touch.quest.display);
        let ru = nfs_game::photo::is_russian(&self.fe.strings);
        Some(match key {
            "Graphics.Resolutions" => {
                let rows = modes
                    .sizes
                    .iter()
                    .map(|&(w, h)| {
                        let suffix = if (w, h) == modes.native {
                            if ru {
                                " родное"
                            } else {
                                " native"
                            }
                        } else if (w, h) == modes.recommended {
                            " XR"
                        } else {
                            ""
                        };
                        format!("{w} x {h}{suffix}")
                    })
                    .collect();
                (rows, modes.sizes.iter().position(|s| *s == current.size)?)
            }
            "Quest.Refresh" => {
                let rows = modes
                    .rates
                    .iter()
                    .map(|&hz| {
                        if hz == 0 {
                            if ru {
                                "авто".into()
                            } else {
                                "auto".into()
                            }
                        } else if ru {
                            format!("{hz} Гц")
                        } else {
                            format!("{hz} Hz")
                        }
                    })
                    .collect();
                (rows, modes.rates.iter().position(|h| *h == current.hz)?)
            }
            _ => (
                [1500, 1501]
                    .into_iter()
                    .map(|id| self.fe.strings.get(id).unwrap_or_default().to_owned())
                    .collect(),
                current.fps as usize,
            ),
        })
    }

    pub(crate) fn quest_step_display(&mut self, key: &str, delta: i32) -> bool {
        let Some((rows, at)) = self.quest_display_rows(key) else {
            return false;
        };
        let next = (at as i32 + delta).rem_euclid(rows.len() as i32) as usize;
        let mut config = self.touch.quest.display;
        let Some(modes) = self.quest_modes() else { return false };
        match key {
            "Graphics.Resolutions" => config.size = modes.sizes[next],
            "Quest.Refresh" => config.hz = modes.rates[next],
            "Quest.FPS" => config.fps = next != 0,
            _ => return false,
        }
        self.touch.quest.display = config;
        tracing::info!(?config, "Quest display choice");
        // Android confirms the applied settings on the next focused XR frame.
        #[cfg(not(target_os = "android"))]
        self.quest_confirm_display();
        true
    }

    pub(super) fn quest_confirm_display(&mut self) {
        let controls = &mut self.touch.quest;
        if controls.display == controls.saved_display {
            return;
        }
        // Attempt each choice once, even when the storage is unavailable.
        controls.saved_display = controls.display;
        if let Err(err) = save(controls.display) {
            tracing::warn!(%err,"Quest display choice could not be saved");
        }
    }

    pub(crate) fn quest_fps_label(&self) -> Option<String> {
        if !self.touch.quest.display.fps || !nfs_renderer::quest_active() {
            return None;
        }
        #[cfg(target_os = "android")]
        let fps = self.renderer.as_ref().and_then(|r| r.quest_fps());
        // A still has no real submission interval.
        #[cfg(not(target_os = "android"))]
        let fps: Option<u32> = None;
        Some(fps.map_or_else(|| "-- FPS".to_owned(), |v| format!("{v} FPS")))
    }
}

#[test]
fn video_prefs_default_to_native_automatic_and_no_counter() {
    assert_eq!(parse(b"{}"), Some(QuestDisplay::default()));
    assert_eq!(
        parse(br#"{"eye":[1680,1760],"hz":90,"fps":true}"#),
        Some(QuestDisplay {
            size: (1680, 1760),
            hz: 90,
            fps: true
        })
    );
    assert_eq!(parse(br#"{"eye":null,"hz":-1,"fps":true}"#).unwrap().hz, 0);
}
