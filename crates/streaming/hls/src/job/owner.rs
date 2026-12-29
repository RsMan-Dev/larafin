/// Who plays a stream: `KillTranscodingJobs` stops by these.
#[derive(Clone, Debug, Default)]
pub struct Owner {
    pub device: Option<String>,
    pub session: Option<String>,
}

impl Owner {
    /// Jellyfin's match, ignoring case: the play session when one is named, else the device.
    pub fn holds(&self, job: &Owner) -> bool {
        let same = |a: &Option<String>, b: &Option<String>| matches!((a, b), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b));
        match &self.session {
            Some(_) => same(&job.session, &self.session),
            None => same(&job.device, &self.device),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Owner;

    #[test]
    fn a_session_holds_its_runs_else_the_device() {
        let job = Owner {
            device: Some("tv".into()),
            session: Some("a".into()),
        };
        assert!(
            Owner {
                device: None,
                session: Some("a".into())
            }
            .holds(&job)
        );
        assert!(
            !Owner {
                device: Some("tv".into()),
                session: Some("b".into())
            }
            .holds(&job)
        );
        assert!(
            Owner {
                device: Some("tv".into()),
                session: None
            }
            .holds(&job)
        );
        assert!(!Owner::default().holds(&job));
    }
}
