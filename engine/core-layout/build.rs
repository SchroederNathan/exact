//! Select layout code from the product’s generated links.
#[path = "../../plan/build/product.rs"]
#[allow(dead_code)]
mod product;

fn main() {
    product::marked("exact_native_slots", product::code_links::NATIVE_SLOTS);
    // A table part selects the grid solver even without an explicit display.
    product::marked("exact_grid_solver", "grid: true");
    product::marked("exact_vertical_text", ".with_vertical_text()");
    product::marked("exact_text_fit", product::code_links::TEXT_FIT);
    product::marked("exact_hyphens", product::code_links::HYPHENS);
    product::marked("exact_view_that_fits", product::code_links::VIEW_THAT_FITS);
    product::marked("exact_text_limit", product::code_links::TEXT_SIZE_LIMIT);
}
