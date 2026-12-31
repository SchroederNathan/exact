//! The first frame of a window that keeps its records on the device.
use super::*;
use exact_collection_door::CollectionOp;
use exact_origin_start::{AsyncClose, Door, Writer};
use exact_partition_writer::{NotPosted, Posted, Refused};
use std::cell::RefCell;
use std::sync::{
    atomic::{AtomicBool, Ordering::SeqCst},
    Arc,
};

const NOTES: &str = r#"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  action add:
    write notes.add(Note(title="New"))
  view:
    column:
      button "Add" press=add
      text (pending(notes) ? "Reading" : "Read")
      list virtualized=true height=96 estimated-item-height=48:
        for note in notes:
          text note.title height=48
"#;

/// Keeps the reads of a window until `released`, then posts them at its next wake.
struct Held {
    writer: Writer<CollectionCapability>,
    reads: RefCell<Vec<Posted<CollectionCapability>>>,
    held: Sender<()>,
    released: Arc<AtomicBool>,
}

impl Door<CollectionCapability> for Held {
    fn post(
        &self,
        work: Posted<CollectionCapability>,
    ) -> Result<(), Box<NotPosted<CollectionCapability>>> {
        let read =
            matches!(&work, Posted::Origin(work) if matches!(work.op, CollectionOp::Read { .. }));
        if !read || self.released.load(SeqCst) {
            return self.writer.post(work);
        }
        self.reads.borrow_mut().push(work);
        self.held.send(()).unwrap();
        Ok(())
    }
    fn pumped(&self) {
        self.writer.pumped();
        if self.released.load(SeqCst) {
            for read in self.reads.take() {
                self.writer.post(read).unwrap();
            }
        }
    }
    fn close(&self) -> Result<usize, Refused> {
        self.writer.close()
    }
}

impl AsyncClose for Held {
    fn detach_on_drop(&mut self) {
        self.writer.detach_on_drop();
    }
    fn worker_ended(&self) -> bool {
        self.writer.worker_ended()
    }
    fn begin_close(&mut self, closed: impl FnOnce(Result<usize, Refused>) + Send + 'static) {
        self.writer.begin_close(closed);
    }
}

/// Opens [`NOTES`] in `root` and calls `check` once the store has its first read to answer. The
/// window closes after `check`.
fn held(
    root: &std::path::Path,
    check: impl FnOnce(&Sender<Action>, &mut Pages, &dyn Fn()),
) -> Result<(), String> {
    let (channels, mut pages) = channels(
        LaunchUrl::default(),
        #[cfg(feature = "commands")]
        false,
    );
    let (app, envelope) = compiled(root, NOTES);
    let input = channels.input.clone();
    let (told, reads) = mpsc::channel();
    let released = Arc::new(AtomicBool::new(false));
    let (gate, path) = (released.clone(), root.join("data/Origin"));
    let window = std::thread::spawn(move || {
        let font = text::Font {
            row: 20.,
            edges: 0.,
            slider: 0.,
            round: true,
            theme: Some(pango::FontDescription::from_string("Sans 12")),
        };
        let size = (540, 480);
        let session = startup::Startup::new(&channels, size)
            .connect(&app, envelope, path, font, false)?
            .unwrap()
            .with_door(|writer| Held {
                writer,
                reads: RefCell::default(),
                held: told,
                released: gate,
            });
        serve::<false, _>(
            session,
            size,
            Default::default(),
            app.images,
            20.,
            channels,
            #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
            None,
        )
    });
    reads.recv_timeout(LIMIT).expect("the first read");
    check(&input, &mut pages, &|| {
        released.store(true, SeqCst);
        input.send(Action::Wake).unwrap();
    });
    released.store(true, SeqCst);
    input.send(Action::End).unwrap();
    window.join().unwrap()
}

#[test]
fn seeded_the_first_press_in_a_device_window_keeps_its_row() {
    let root = tempfile::tempdir().unwrap();
    held(root.path(), |input, pages, release| {
        let send = |action| input.send(action).unwrap();
        // The window changes while the store reads.
        send(Action::Size(520, 470));
        release();
        let first = page(pages);
        assert!(target(&first, "Read").is_some(), "a control showed early");
        assert_eq!(first.size, (520, 470));
        send(Action::Presented(first.receipt.id));
        send(Action::Press(target(&first, "Add").unwrap()));
        wait_for(input, pages, |f| target(f, "New").is_some());
    })
    .unwrap();
    device(root.path(), NOTES, LaunchUrl::default(), |_, pages| {
        assert!(
            target(&page(pages), "New").is_some(),
            "the row was not kept"
        );
    });
}

#[test]
fn seeded_a_device_window_can_close_before_its_first_read() {
    let root = tempfile::tempdir().unwrap();
    held(root.path(), |_, pages, _| {
        assert!(pages.try_recv().is_err())
    })
    .unwrap();
}
