use super::{LeftOutReason, PackParams, PackResult};
use crate::schema::tests::{assert_keys, closed_list, names_of};
use crate::schema::{input_schema_for, output_schema_for};

#[test]
fn schemas_and_the_key_check_agree() {
    assert_keys(input_schema_for::<PackParams>(), &["include_outside", "path"]);
}

/// Why a linked file is left out of a pack is a closed list: the schema names every reason, and
/// nothing else.
#[test]
fn the_reasons_a_file_is_left_out_are_a_closed_list() {
    assert_eq!(closed_list(&output_schema_for::<PackResult>(), "LeftOutReason"), names_of(&LeftOutReason::ALL));
}
