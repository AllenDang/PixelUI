use super::*;
use std::{collections::VecDeque, sync::mpsc};

#[test]
fn queue_has_per_window_backpressure_and_returns_unsent_payloads() {
    let mailbox = Arc::new(Mailbox::default());
    let other = Arc::new(Mailbox::default());
    let mut queue = VecDeque::new();
    for item in 0..CAPACITY {
        assert_eq!(
            post(&mailbox, item, |event| {
                queue.push_back(event);
                Ok(())
            }),
            Ok(())
        );
    }
    assert_eq!(
        post(&mailbox, String::from("retry"), |_| panic!(
            "full queues don't post wakes"
        )),
        Err(UiSendError::Full(String::from("retry")))
    );
    assert_eq!(post(&other, 0, |_| Ok(())), Ok(()));
    let Incoming::Message(first) = queue.pop_front().unwrap().into_incoming() else {
        panic!("expected the first queued message")
    };
    assert_eq!(unpack::<usize>(first), 0);
    assert_eq!(
        post(&mailbox, CAPACITY, |event| {
            queue.push_back(event);
            Ok(())
        }),
        Ok(())
    );
    let values = queue
        .into_iter()
        .map(|event| unpack::<usize>(event.message))
        .collect::<Vec<_>>();
    assert_eq!(values, (1..=CAPACITY).collect::<Vec<_>>());
    assert_eq!(mailbox.0.load(Ordering::Acquire), 0);
}

#[test]
fn workers_own_their_payload_and_a_closed_target_never_accepts_another() {
    #[derive(Debug)]
    struct NotSync(std::cell::Cell<u8>);
    fn shareable<T: Send + Sync + Clone>() {}
    shareable::<UiSender<NotSync>>();
    let (tx, rx) = mpsc::channel();
    let mailbox = Arc::new(Mailbox::default());
    let worker_mailbox = mailbox.clone();
    std::thread::spawn(move || {
        post(&worker_mailbox, NotSync(std::cell::Cell::new(7)), |event| {
            tx.send(event).unwrap();
            Ok(())
        })
        .unwrap();
    })
    .join()
    .unwrap();
    let pending = rx.try_recv().unwrap();
    let replacement = Arc::new(Mailbox::default());
    assert!(Arc::ptr_eq(&mailbox, &pending.permit.0));
    assert!(!Arc::ptr_eq(&replacement, &pending.permit.0));
    assert_eq!(unpack::<NotSync>(pending.message).0.get(), 7);
    mailbox.close();
    assert_eq!(
        post(&mailbox, 42, |_| panic!("closed queues don't post wakes")),
        Err(UiSendError::Closed(42))
    );
}

#[test]
fn native_loop_rejection_returns_the_original_payload_and_closes_the_mailbox() {
    let mailbox = Arc::new(Mailbox::default());
    let mut accepted = None;
    post(&mailbox, "accepted", |event| {
        accepted = Some(event);
        Ok(())
    })
    .unwrap();
    assert_eq!(
        post(&mailbox, "retry elsewhere", Err),
        Err(UiSendError::Closed("retry elsewhere"))
    );
    drop(accepted);
    assert_eq!(mailbox.0.load(Ordering::Acquire), CLOSED);
    assert_eq!(
        post(&mailbox, 1, |_| panic!("native loop already closed")),
        Err(UiSendError::Closed(1))
    );
}
