//! The window of a collection as a program with packages runs it (LLP 1231.000 D29).
use super::*;
use crate::providers::Services;
use exact_plan::Plan;
use sha2::{Digest, Sha256};

pub(in crate::desktop) struct Notes {
    pub input: Sender<Action>,
    pages: Pages,
    last: Option<Frame>,
    handle: Option<std::thread::JoinHandle<Result<(), String>>>,
    _root: tempfile::TempDir,
}

impl Notes {
    /// Opens the app in the folder `app`, with the bytecode of its app.ts and the packages that
    /// `services` starts.
    pub fn linked(
        app: &std::path::Path,
        module: Option<Vec<u8>>,
        services: impl FnOnce(&Plan) -> Services,
    ) -> Self {
        let source = app.join("app.contract");
        let contract::PortCompiled::Collection(compiled) =
            contract::compile_path_ported_for_target(&source, "linux").unwrap()
        else {
            panic!("expected a collection")
        };
        let plan = compiled.plan.plan();
        let linked = api::providers::Linked {
            collection: Some(compiled.envelope),
            module,
            ..Default::default()
        };
        let described = linked.describe(app, plan, false).unwrap();
        let bytes = api::encode(&described, plan).unwrap();
        let digest = Sha256::digest(&bytes).into();
        let (opened, plan) = api::providers::decode(&bytes, digest).unwrap();
        let envelope = api::origin::collection(&opened).unwrap().unwrap();
        #[cfg_attr(not(feature = "script"), allow(unused_mut))]
        let mut calls = services(&plan);
        #[cfg(feature = "script")]
        if let Some(api::Payload::Providers(data)) = &opened.payload {
            if let Some(module) = &data.module {
                calls.run_script(&plan, module.clone()).unwrap();
            }
        }
        let root = tempfile::tempdir().unwrap();
        let linked: script::Connect =
            Box::new(move |_, input| Ok(script::CollectionCalls::linked(calls, input)));
        let entry = LaunchUrl::default();
        let (input, pages, handle) = start(root.path(), opened, envelope, entry, Some(linked));
        Self {
            input,
            pages,
            last: None,
            handle: Some(handle),
            _root: root,
        }
    }

    /// Whether a frame that has arrived shows `text`.
    pub fn shows(&mut self, text: &str) -> bool {
        while let Ok(frame) = self.pages.try_recv() {
            let frame = frame.unwrap();
            self.input
                .send(Action::Presented(frame.receipt.id))
                .unwrap();
            self.last = Some(frame);
        }
        self.last
            .as_ref()
            .is_some_and(|f| target(f, text).is_some())
    }

    pub fn target(&self, text: &str) -> Target {
        target(self.last.as_ref().unwrap(), text).unwrap()
    }

    #[track_caller]
    pub fn wait(&mut self, text: &str) -> Target {
        while !self
            .last
            .as_ref()
            .is_some_and(|f| target(f, text).is_some())
        {
            let frame = page(&mut self.pages);
            self.input
                .send(Action::Presented(frame.receipt.id))
                .unwrap();
            self.last = Some(frame);
        }
        self.target(text)
    }

    pub fn press(&mut self, button: &str) {
        let button = self.wait(button);
        self.input.send(Action::Press(button)).unwrap();
    }
}

impl Drop for Notes {
    fn drop(&mut self) {
        let _ = self.input.send(Action::End);
        let ended = self.handle.take().unwrap().join();
        if !std::thread::panicking() {
            ended.unwrap().unwrap();
        }
    }
}
