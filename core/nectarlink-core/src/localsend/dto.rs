// SPDX-License-Identifier: MPL-2.0

use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MulticastDto {
    pub(super) alias: String,
    #[serde(default = "default_version")]
    pub(super) version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) device_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) device_type: Option<String>,
    #[serde(default)]
    pub(super) fingerprint: String,
    #[serde(default = "default_port")]
    pub(super) port: u16,
    #[serde(default = "default_protocol")]
    pub(super) protocol: String,
    #[serde(default)]
    pub(super) download: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) announce: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) announcement: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InfoDto {
    pub(super) alias: String,
    #[serde(default = "default_version")]
    pub(super) version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) device_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) device_type: Option<String>,
    #[serde(default)]
    pub(super) fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) protocol: Option<String>,
    #[serde(default)]
    pub(super) download: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FileDto {
    pub(super) id: String,
    pub(super) file_name: String,
    pub(super) size: u64,
    pub(super) file_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PrepareUploadRequestDto {
    pub(super) info: InfoDto,
    pub(super) files: HashMap<String, FileDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PrepareUploadResponseDto {
    pub(super) session_id: String,
    pub(super) files: HashMap<String, String>,
}

fn default_version() -> String {
    LOCALSEND_PROTOCOL_VERSION.into()
}

fn default_port() -> u16 {
    LOCALSEND_DEFAULT_PORT
}

fn default_protocol() -> String {
    "https".into()
}

pub(super) fn device_kind_str(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Phone => "mobile",
        DeviceKind::Tablet => "tablet",
        DeviceKind::Desktop | DeviceKind::Laptop | DeviceKind::Unknown => "desktop",
        DeviceKind::Server => "server",
    }
}
