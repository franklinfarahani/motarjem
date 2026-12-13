use super::{Library, Settings, needs_conversion, size_of};

#[derive(Debug, PartialEq, Eq)]
pub enum AfterInstall {
    Choose(String),
    Preview,
    Generate,
}

pub struct DownloadPlan {
    pub packages: Vec<String>,
    pub total_bytes: u64,
    pub after: AfterInstall,
}

impl DownloadPlan {
    fn new(packages: Vec<String>, after: AfterInstall) -> Self {
        let total_bytes = packages.iter().map(|id| size_of(id)).sum();
        Self {
            packages,
            total_bytes,
            after,
        }
    }

    /// A local model folder cannot provide the caption tool needed for conversion.
    pub fn requires_caption_tool(&self) -> bool {
        matches!(&self.after, AfterInstall::Choose(id) if needs_conversion(id))
            && self.packages.iter().any(|id| id == "caption")
    }
}

impl Library {
    pub fn needed(&self, prefs: &Settings, lang: &str) -> Vec<String> {
        self.plan_caption(prefs, lang).packages
    }
    pub fn plan_caption(&self, prefs: &Settings, lang: &str) -> DownloadPlan {
        let mut missing: Vec<String> = prefs
            .caption_packages(lang)
            .into_iter()
            .filter(|id| !self.ready(id))
            .map(str::to_owned)
            .collect();
        if self.program("ffmpeg").is_none() {
            missing.push("video".into());
        }
        DownloadPlan::new(missing, AfterInstall::Generate)
    }

    pub fn plan_package(&self, id: &str) -> DownloadPlan {
        let after = if id == "video" {
            AfterInstall::Preview
        } else {
            AfterInstall::Choose(id.to_owned())
        };
        let mut packages = Vec::new();
        if !self.ready(id) {
            if needs_conversion(id) && !self.ready("caption") {
                packages.push("caption".into());
            }
            packages.push(id.to_owned());
        }
        DownloadPlan::new(packages, after)
    }
}
