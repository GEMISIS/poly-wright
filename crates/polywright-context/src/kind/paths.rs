//! Where a layout puts an item's files: a part's file, and a piece's.

use panel_spec::path::ProjectPath;

use super::{Layout, adopt};

impl Layout {
    /// The project file for part `n` of `slot` of the item `id`, with the
    /// extension `ext`; the message says why the result is not a project
    /// path. An adopting layout puts a new item's part in the item's own
    /// folder, when it knows where that is ([`Layout::item_dir`]), at a
    /// path its slot's glob matches, so the item store finds it there: one
    /// named file as it is (`manifest = "Cargo.toml"`), and a glob filled
    /// in (`src/**/*.rs` is `src/<id>.rs`, `{id}.*` is `<id>.<ext>`).
    /// Each `n` has a path of its own: a file pattern without `{n}` names
    /// the second file `<name>-2.<ext>`, as an adopting layout does.
    pub fn path_for(
        &self,
        id: &str,
        slot: &str,
        n: usize,
        ext: &str,
    ) -> Result<ProjectPath, String> {
        self.place(id, slot, n, ext, false)
    }

    /// The project file for piece `n` of `slot`, a part that keeps one
    /// file per piece, of the item `id`: as [`Layout::path_for`] gives it,
    /// but a file pattern without `{n}` numbers every piece, the first too
    /// (`<name>-1.<ext>`, `<name>-2.<ext>`...), so a set's files read in
    /// order. An item that holds the first piece under its bare name (from
    /// before) keeps [`Layout::path_for`]'s names, so its files stay one
    /// set of names.
    pub fn piece_path_for(
        &self,
        id: &str,
        slot: &str,
        n: usize,
        ext: &str,
    ) -> Result<ProjectPath, String> {
        self.place(id, slot, n, ext, true)
    }

    /// The project file for the piece called `name` of `slot`, a part that
    /// keeps a named picture a file, of the item `id`: `<id>-<name>.<ext>`
    /// in the folder [`Layout::path_for`] puts the part's files in.
    pub fn named_path_for(
        &self,
        id: &str,
        slot: &str,
        name: &str,
        ext: &str,
    ) -> Result<ProjectPath, String> {
        let first = self.path_for(id, slot, 1, ext)?;
        let dir = first.parent().unwrap_or_default();
        ProjectPath::new(&format!("{dir}/{id}-{name}.{ext}"))
    }

    /// The project file for part `n` of `slot` of the item `id`, with the
    /// extension `ext`, the first numbered too when `first`.
    fn place(
        &self,
        id: &str,
        slot: &str,
        n: usize,
        ext: &str,
        first: bool,
    ) -> Result<ProjectPath, String> {
        let named = self
            .parts
            .get(slot)
            .map(|glob| glob.replace("{id}", id))
            .and_then(|glob| adopt::fill(&glob, &adopt::numbered(id, n), ext))
            .zip(self.item_dir(id));
        if let Some((name, dir)) = named {
            return ProjectPath::new(&format!("{dir}/{name}"));
        }
        let mut file = self
            .file
            .replace("{id}", id)
            .replace("{slot}", slot)
            .replace("{n}", &n.to_string())
            .replace("{ext}", ext);
        // A pattern that numbers nothing still gives each file of a slot
        // that holds many its own name: the second is `<name>-2.<ext>`.
        if (n > 1 || first) && !self.file.contains("{n}") {
            let (dir, name) = match file.rsplit_once('/') {
                Some((dir, name)) => (format!("{dir}/"), name),
                None => (String::new(), file.as_str()),
            };
            let name = match name.rsplit_once('.') {
                Some((stem, ext)) if !stem.is_empty() => format!("{stem}-{n}.{ext}"),
                _ => format!("{name}-{n}"),
            };
            file = format!("{dir}{name}");
        }
        ProjectPath::new(&format!("{}/{file}", self.folder))
    }
}
