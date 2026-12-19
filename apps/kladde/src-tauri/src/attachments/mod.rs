pub mod attachment_text;
pub mod background_uploads;
pub mod cloud_parts;
mod counted_upload;
pub mod downloads;
pub mod downloads_folder;
pub mod encrypted_files;
pub mod file_reading;
pub mod ipc_file_data;
pub mod keeping;
pub mod media_stream;
pub mod network;
pub mod part_files;
pub mod part_migration;
pub mod pdf_documents;
pub mod pdf_editing;
mod pdf_increment;
mod pdf_stream;
pub mod plain_parts;
pub mod previews;
pub mod relay_blobs;
pub mod search_index;
pub mod shared_texts;
pub mod text_and_previews;
mod transfer_gate;
pub mod transfers;
pub mod uploads;

#[cfg(test)]
mod local_parts_tests;

#[cfg(test)]
mod scratch;

#[cfg(test)]
mod tests;
