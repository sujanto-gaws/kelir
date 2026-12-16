//! RAD metadata domain types (FR-RAD-002, FR-RAD-003).

pub mod action;
pub mod form;
pub mod list;
pub mod lookup;
pub mod menu;
pub mod render;
pub mod submission;

pub use kelir_schema::rad::domain::{engine, jfss, validation};

pub use form::{
    validate_create_form, validate_update_form, CreateFormRequest, Form, FormQuery, FormStatus,
    FormSummary, UpdateFormRequest, MAX_DEFINITION_BYTES,
};
pub use list::{
    validate_create_list, validate_update_list, CreateListRequest, ListColumnInput, ListDefinition,
    ListDefinitionQuery, ListFilterInput, ListStatus, ListSummary, UpdateListRequest,
};
pub use lookup::{LookupOption, LookupQuery, LookupSource};
