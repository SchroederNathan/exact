//! The publisher and the packed toolchain use the same reader binaries.

// Functions keep the reader bytes out of the crate metadata.
macro_rules! reader {
    ($name:ident, $file:literal) => {
        pub fn $name() -> &'static [u8] {
            include_bytes!(concat!(env!("OUT_DIR"), "/", $file, ".wasm"))
        }
    };
}

reader!(atoms, "atoms");
reader!(atom_handles, "atom-handles");
reader!(atom_moves, "atom-moves");
reader!(editor, "editor");
reader!(editor_read, "editor-read");
reader!(handles, "handles");
reader!(handles_read, "handles-read");
reader!(links, "links");
reader!(mapped, "mapped");
reader!(moves, "moves");
reader!(moves_read, "moves-read");
reader!(plain, "plain");
reader!(reader, "reader");
reader!(read_atoms, "read-atoms");
