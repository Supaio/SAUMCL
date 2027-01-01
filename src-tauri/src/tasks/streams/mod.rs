pub mod desc;
mod handle;
pub mod reporter;
mod unit;

use futures::Stream;
use pin_project::pin_project;
use serde::{Deserialize, Serialize};
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::task::{Context, Poll};
use unit::Unit;

pub use desc::{GDesc, PDesc};
pub use handle::PHandle;
use reporter::*;

#[pin_project]
pub struct ProgressStream<M, U, S, P>
where
  M: Stream<Item = U>,
  U: Unit,
  S: Sink,
  P: Clone + Serialize + for<'de> Deserialize<'de>,
{
  #[pin]
  stream: M,
  handle: Arc<RwLock<PHandle<S, P>>>,
}

impl<M, U, S, P> ProgressStream<M, U, S, P>
where
  M: Stream<Item = U>,
  U: Unit,
  S: Sink,
  P: Clone + Serialize + for<'de> Deserialize<'de>,
{
  pub fn new(stream: M, handle: Arc<RwLock<PHandle<S, P>>>) -> Self {
    Self { stream, handle }
  }
}

impl<M, U, S, P> Stream for ProgressStream<M, U, S, P>
where
  M: Stream<Item = U>,
  U: Unit,
  S: Sink,
  P: Clone + Serialize + for<'de> Deserialize<'de>,
{
  type Item = U;

  fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
    {
      let mut h = self.handle.write().unwrap();
      let state = h.status();
      if state.is_stopped() {
        // Store the waker so we can be woken up when resumed
        h.store_waker(cx.waker().clone());
        return Poll::Pending;
      }

      if !state.is_in_progress() {
        return Poll::Ready(None);
      }
    }

    let p = self.project();

    let next = p.stream.poll_next(cx);
    if let Poll::Ready(Some(item)) = &next {
      p.handle
        .write()
        .unwrap()
        .report_progress(cx, item.unit_size());
    }
    next
  }
}
