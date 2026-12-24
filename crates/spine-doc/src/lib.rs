//! Rich-text document model for SpineWriter. UI-independent.

mod history;
mod model;
mod ops;
mod xhtml;

pub use history::History;
pub use model::{
    attr, normalize_runs, set_attr, without_id, Attrs, Block, Document, Marks, Run, ANCHOR_CHAR,
};
pub use ops::{
    block_starts, delete_backward, ensure_nonempty, delete_forward, delete_range, flat_text, insert_block, kind_at, marks_at,
    insert_text, locate, position_of, set_block_kind, set_link, split_block, text_between,
    toggle_mark, total_len, BlockKind, Mark, Selection, OBJECT_CHAR,
};
pub use ops::{
    adjacent_cell, add_row_for_tab, cell_grid, in_cell, insert_blocks, insert_table, link_at, position_of_id,
    table_edit, table_span, CellAt, TableEdit, MAX_TABLE,
};
pub use xhtml::{from_xhtml, head_of, to_xhtml, ParseError};
