//! Boxes that have left the page and show until their `-exact-exit-animation` ends. The page has an empty box in
//! the place of each, which shows a page of its own, made from the last scene that had the box.
use super::{
    colours, faded, opacity,
    turned::{Changes, Turned},
    uniform::{self, Colours, Look, Page, Pose},
    varies, File, Links,
};
use display::{
    host::motion::exits::Leaving,
    paint::{Effect, Palette},
};
use exact_scene::{Item, Kind, Node, Snapshot};
use std::collections::{HashMap, HashSet};

pub(super) struct Left {
    of: Leaving,
    /// What the page calls the box.
    pub name: u32,
    /// What this page calls each node that is in the box. Another node can have its number now.
    names: HashMap<u32, u32>,
    pub links: Vec<Links>,
}

impl Left {
    /// `taken` counts the names that the others have.
    pub fn new(of: &Leaving, taken: u32) -> Self {
        // The page itself has the last number, and the engine counts from the first.
        let name = super::PAGE - 1 - taken;
        let mut names = HashMap::new();
        let mut nodes = vec![of.id];
        while let Some(node) = nodes.pop() {
            names.insert(node, name - names.len() as u32);
            let item = of.picture.scene.item(node);
            nodes.extend(item.iter().flat_map(|item| &item.children));
        }
        Self {
            of: of.clone(),
            name,
            names,
            links: Vec::new(),
        }
    }

    /// How many nodes it has.
    pub fn count(&self) -> u32 {
        self.names.len() as u32
    }

    /// Names one box from when it leaves until it is gone.
    pub fn key(&self) -> u64 {
        self.of.key
    }

    /// What the last scene that had the box calls it.
    pub fn id(&self) -> u32 {
        self.of.id
    }

    pub fn sources(&self) -> impl Iterator<Item = &str> {
        let nodes = self.of.picture.companion.nodes.iter();
        let nodes = nodes.filter(|(node, _)| self.names.contains_key(node));
        nodes.filter_map(|(_, meta)| meta.image_source.as_deref())
    }

    /// How the page shows the box now.
    pub fn effect(&self, palette: Palette) -> Effect {
        let old = &self.of.picture;
        let own = self.of.effect.opacity;
        let shown = opacity(&old.scene, &old.companion, palette)(self.of.id, own);
        Effect {
            opacity: Some(shown),
            ..self.of.effect
        }
    }

    /// The boxes in it that have pages of their own, itself the first, and what motion showed of its nodes. They
    /// stay as they were when it left.
    pub fn pages<'a>(
        &'a self,
        reader: &'a mut uniform::Reader<File>,
        (now, scene): (&Turned, &Snapshot),
        again: impl Fn(u32) -> bool,
        palette: Palette,
        scale: f32,
    ) -> (Vec<uniform::Turned<File>>, Vec<Look>) {
        let (old, top) = (&self.of.picture, self.of.id);
        let opacity = opacity(&old.scene, &old.companion, palette);
        let effect = |node| match node == top {
            true => Effect {
                background: self.of.effect.background,
                ..Effect::default()
            },
            false => old.effects.get(&node).copied().unwrap_or_default(),
        };
        let changes = Changes {
            effect: Some(&effect),
            rests: true,
        };
        let nodes = self.names.keys().copied();
        let before = Turned::default();
        let mut inner = changes.find(
            (&old.scene, nodes),
            opacity,
            &[],
            &before,
            scale,
            &HashSet::new(),
            &[],
        );
        if palette.contrast().is_some() {
            inner.played.retain(|look| look.opacity().is_some());
        }
        let place = |scene: &Snapshot, node| scene.window_frame(node).unwrap_or_default();
        let (to, from) = (place(scene, self.name), place(&old.scene, top));
        let moved = [to.0 - from.0, to.1 - from.1];
        let mut posed: Vec<u32> = inner.poses.keys().copied().chain([top]).collect();
        posed.sort_unstable();
        let faded = faded(&old.scene, &old.companion, palette);
        let known = uniform::Known {
            layers: &old.apart(),
            links: &self.links,
            faded: &faded,
            looks: &inner.played,
            posed: &posed,
            colours: Colours {
                of: &colours(&old.scene, &old.companion, palette),
                all: varies(&old.companion, palette),
            },
            forced: palette.contrast().map(|system| system.link),
            ..Default::default()
        };
        let scheme = super::scheme(palette);
        let pages = posed.iter().map(|&node| {
            let name = self.names[&node];
            let (pose, (scale, by)) = match inner.poses.get(&node) {
                Some(pose) => {
                    let [x, y] = moved.map(f64::from);
                    let pose = pose.after(Pose::moved([-x, -y]));
                    (Pose::moved([x, y]).after(pose), inner.upright[&node])
                }
                None => (now.poses[&name], now.upright[&name]),
            };
            let sheet = again(name).then(|| {
                let by = [by[0] + moved[0], by[1] + moved[1]];
                reader.read_posed(&old.scene, node, &known, scheme, scale, by)
            });
            let mut sheet = sheet.flatten();
            if let Some(sheet) = &mut sheet {
                self.rename(&mut sheet.page);
            }
            uniform::Turned {
                node: name,
                sheet,
                scale,
                by,
                pose,
            }
        });
        let pages = pages.collect();
        let played = inner.played.iter();
        let played = played.map(|look| Look::played(self.names[&look.node], look.other));
        (pages, played.collect())
    }

    /// Has a page call the nodes as the page around it does.
    fn rename(&self, page: &mut Page) {
        for change in &mut page.changes {
            change.look = Look::played(self.names[&change.look.node], change.look.other);
        }
        let posed = page.posed.iter_mut().map(|posed| &mut posed.node);
        let groups = page.groups.iter_mut().map(|group| &mut group.node);
        for node in posed.chain(groups) {
            *node = self.names.get(node).copied().unwrap_or(*node);
        }
    }
}

/// The scene with an empty box in the place of each box that has left it, over all else in its parent.
pub(super) fn with(scene: &Snapshot, left: &[Left]) -> Result<Snapshot, String> {
    let (mut around, mut boxes) = (Vec::<Item>::new(), vec![]);
    for left in left {
        let old = left.of.picture.scene.item(left.of.id);
        let parent = left.of.parent;
        let at = match around.iter().position(|item| item.node.node == parent) {
            Some(at) => at,
            None => {
                around.push(scene.item(parent).ok_or("no such parent")?.clone());
                around.len() - 1
            }
        };
        around[at].children.push(left.name);
        let Node {
            x,
            y,
            width,
            height,
            ..
        } = old.ok_or("no such box")?.node;
        let node = Node::new(left.name, 1, Kind::Box as u32, 0, x, y, width, height);
        boxes.push(Item {
            node,
            children: vec![],
        });
    }
    around.append(&mut boxes);
    let mut header = scene.header;
    (header.base, header.revision) = (header.revision, header.revision + 1);
    (header.whole, header.tables) = (0, 0);
    let sides = Default::default();
    let change = exact_scene::encode_iter(header, scene.roots(), around.iter(), &sides, vec![])?;
    let mut all = scene.clone();
    all.apply(&change)?;
    Ok(all)
}
