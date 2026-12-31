use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum IdleWindowAction {
  #[default]
  Keep,
  Restore,
  ExitIfHidden,
}

#[derive(Default)]
pub(crate) struct LaunchWindowState {
  running: HashSet<u64>,
  idle_action: IdleWindowAction,
}

impl LaunchWindowState {
  pub(super) fn start(&mut self, id: u64) {
    self.running.insert(id);
  }

  pub(super) fn is_running(&self, id: u64) -> bool {
    self.running.contains(&id)
  }

  pub(super) fn is_idle(&self) -> bool {
    self.running.is_empty()
  }

  pub(super) fn minimized(&mut self) {
    self.idle_action = IdleWindowAction::Restore;
  }

  pub(super) fn hidden(&mut self) {
    if self.idle_action == IdleWindowAction::Keep {
      self.idle_action = IdleWindowAction::ExitIfHidden;
    }
  }

  pub(super) fn finish(&mut self, id: u64) -> IdleWindowAction {
    if self.running.remove(&id) && self.is_idle() {
      std::mem::take(&mut self.idle_action)
    } else {
      IdleWindowAction::Keep
    }
  }
}

#[cfg(test)]
mod tests {
  use super::{IdleWindowAction, LaunchWindowState};

  #[test]
  fn restores_only_after_the_last_game_exits() {
    let mut windows = LaunchWindowState::default();
    windows.start(1);
    windows.minimized();
    windows.start(2);

    assert_eq!(windows.finish(1), IdleWindowAction::Keep);
    assert!(windows.is_running(2));
    assert!(!windows.is_running(1));
    assert_eq!(windows.finish(2), IdleWindowAction::Restore);
    assert!(windows.is_idle());
    assert_eq!(windows.finish(2), IdleWindowAction::Keep);
  }

  #[test]
  fn an_exit_before_readiness_leaves_the_window_alone() {
    let mut windows = LaunchWindowState::default();
    windows.start(1);
    assert_eq!(windows.finish(1), IdleWindowAction::Keep);
    assert!(!windows.is_running(1));
  }

  #[test]
  fn previously_minimized_window_restores_even_if_another_game_hides_it() {
    let mut windows = LaunchWindowState::default();
    windows.start(1);
    windows.minimized();
    windows.start(2);
    windows.hidden();

    assert_eq!(windows.finish(1), IdleWindowAction::Keep);
    assert_eq!(windows.finish(2), IdleWindowAction::Restore);

    windows.start(3);
    windows.hidden();
    assert_eq!(windows.finish(3), IdleWindowAction::ExitIfHidden);
  }
}
