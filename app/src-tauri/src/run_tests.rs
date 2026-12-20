//! The run tests: a turn that panics, a claim that is dropped, and the order a run closes in.

use super::*;

#[tokio::test]
async fn a_turn_that_panics_frees_its_slot_and_does_not_save() {
    let registry = Arc::new(Registry::new());
    let run = registry
        .claim("c1", Arc::new(Approvals::new()))
        .unwrap()
        .keep();
    let mut done = run.done.subscribe();
    drive(registry.clone(), run.clone(), (), async {
        panic!("the turn panicked (test)")
    });
    done.wait_for(|d| *d).await.unwrap();
    assert!(!run.saved.load(Ordering::SeqCst));
    assert!(
        registry.find("c1").is_none(),
        "the slot is free once done is set"
    );
}

/// A model client that waits until the test holds the registry lock, then panics.
struct Boom(Arc<std::sync::atomic::AtomicBool>);

#[async_trait::async_trait]
impl lm_model::ModelClient for Boom {
    async fn chat(
        &self,
        _: &lm_model::ChatRequest,
        _: &CancellationToken,
        _: &mut (dyn FnMut(lm_model::Delta) + Send),
    ) -> Result<lm_model::ChatResponse, lm_model::ModelError> {
        while !self.0.load(Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        panic!("the model client panicked (test)")
    }
}

/// A sink that keeps every event it is sent.
#[derive(Default)]
struct Keep(Mutex<Vec<crate::ui_event::UiEvent>>);

impl crate::pump::Sink for Keep {
    fn send(&self, batch: Vec<crate::ui_event::UiEnvelope>) -> bool {
        lock(&self.0).extend(batch.into_iter().map(|e| e.event));
        true
    }
}

/// The order at the end of a run: the slot is freed before the agent is dropped, so the
/// stream closes only after the slot is free. With the lock held, no `RunClosed` may arrive,
/// and after a panic the sink gets `RunClosed { saved: false }`. Swapping the two steps in
/// `drive` makes this test fail.
#[tokio::test(flavor = "multi_thread")]
async fn a_panicking_run_frees_its_slot_before_its_sink_hears_it_closed() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("harness.toml"),
        "tools = [\"list_dir\"]\nsystem_prompt = \"s.md\"\ndefault_model = \"m\"\n",
    )
    .unwrap();
    let cfg = lm_core::config::load_harness(dir.path()).unwrap();
    let path = dir.path().join("e.db");
    let held = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let agent = Arc::new(Agent::new(
        Box::new(Boom(held.clone())),
        lm_tools::Registry::checked(&cfg.tools).unwrap(),
        lm_store::Store::open(&path).unwrap(),
        cfg,
        "x".into(),
        "m".into(),
    ));
    let registry = Arc::new(Registry::new());
    let run = registry
        .claim("c1", Arc::new(Approvals::new()))
        .unwrap()
        .keep();
    let sink = Arc::new(Keep::default());
    crate::pump::spawn(crate::pump::PumpSpec {
        rx: agent.subscribe(),
        sink: sink.clone(),
        store: Arc::new(lm_store::Store::open(&path).unwrap()),
        run: run.clone(),
        conversation: "c1".into(),
        turn: 1,
        skip: vec![],
        replay: false,
        announce: None,
    });
    let closed = |s: &Keep| {
        lock(&s.0)
            .iter()
            .any(|e| matches!(e, crate::ui_event::UiEvent::RunClosed { saved: false }))
    };
    // Hold the registry lock while the run ends: the slot cannot be freed yet.
    let (r2, h2, s2) = (registry.clone(), held.clone(), sink.clone());
    let early = tokio::task::spawn_blocking(move || {
        let guard = lock(&r2.state);
        h2.store(true, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(700));
        let early = lock(&s2.0)
            .iter()
            .any(|e| matches!(e, crate::ui_event::UiEvent::RunClosed { .. }));
        drop(guard);
        early
    });
    spawn(
        registry.clone(),
        run,
        agent,
        Conversation::new(
            dir.path().to_path_buf(),
            lm_core::permissions::PermissionMode::FullAccess,
        ),
        "go".into(),
    );
    assert!(
        !early.await.unwrap(),
        "no RunClosed while the slot is still held"
    );
    let mut waited = 0;
    while !closed(&sink) && waited < 1000 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        waited += 1;
    }
    assert!(
        closed(&sink),
        "the sink gets RunClosed with saved: false after the panic"
    );
    assert!(registry.find("c1").is_none(), "the slot is free");
}

#[tokio::test]
async fn a_claim_that_is_dropped_frees_its_slot_and_marks_it_done() {
    let registry = Arc::new(Registry::new());
    let claim = registry.claim("c1", Arc::new(Approvals::new())).unwrap();
    let run = claim.run.clone().unwrap();
    drop(claim);
    assert!(*run.done.subscribe().borrow());
    assert!(registry.find("c1").is_none());
}

#[tokio::test]
async fn no_slot_is_claimed_after_shutdown_begins() {
    let registry = Arc::new(Registry::new());
    let _ = registry.close();
    let err = registry.claim("c1", Arc::new(Approvals::new())).err();
    assert!(matches!(err, Some(AppError::ShuttingDown)));
}
