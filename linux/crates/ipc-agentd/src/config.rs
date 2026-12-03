use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub listen: String,
    pub tls: bool,
    pub tls_cert: PathBuf,
    pub tls_key: PathBuf,
    /// One lowercase hex SHA-256 per line; the plaintext tokens never live on the device.
    pub token_hashes_file: PathBuf,
    pub device_file: PathBuf,
    pub db_path: PathBuf,
    pub iod_socket: PathBuf,
    pub metrics_json: PathBuf,
    pub upload_dir: PathBuf,
    pub max_upload_mb: u64,
    pub update_pubkey: PathBuf,
    pub installed_file: PathBuf,
    pub managed_services: Vec<String>,
    pub firmware: FirmwareConfig,
    pub llm: LlmConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct FirmwareConfig {
    /// SMP client executable (Go `mcumgr` by default).
    pub tool: String,
    /// Connection arguments prepended to every invocation.
    pub conn_args: Vec<String>,
    /// Seconds to wait for the MCU to come back after reset.
    pub reboot_wait_s: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LlmConfig {
    pub backends: Vec<LlmBackend>,
    /// Ollama native API (model pull), e.g. http://127.0.0.1:11434
    pub ollama_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LlmBackend {
    pub name: String,
    /// "ollama" | "llamacpp" | "openai" (any OpenAI-compatible server)
    pub kind: String,
    /// OpenAI-compatible base URL ending in /v1
    pub base_url: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct DeviceFile {
    pub variant: String,
    pub serial: String,
    pub display: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            listen: "0.0.0.0:8443".into(),
            tls: true,
            tls_cert: "/etc/ipc/tls/agent.crt".into(),
            tls_key: "/etc/ipc/tls/agent.key".into(),
            token_hashes_file: "/etc/ipc/tokens.sha256".into(),
            device_file: "/etc/ipc/device.toml".into(),
            db_path: ipc_common::DEFAULT_DB.into(),
            iod_socket: ipc_common::IOD_SOCKET.into(),
            metrics_json: ipc_common::METRICS_JSON.into(),
            upload_dir: "/var/lib/ipc/uploads".into(),
            max_upload_mb: 2048,
            update_pubkey: "/etc/ipc/update-ed25519.pub".into(),
            installed_file: "/var/lib/ipc/installed.json".into(),
            managed_services: vec![
                "ipc-sysmond.service".into(),
                "ipc-iod.service".into(),
                "ipc-agentd.service".into(),
                "ollama.service".into(),
                "llama-server.service".into(),
                "ipc-kiosk.service".into(),
                "ssh.service".into(),
                "chrony.service".into(),
            ],
            firmware: FirmwareConfig::default(),
            llm: LlmConfig::default(),
        }
    }
}

impl Default for FirmwareConfig {
    fn default() -> Self {
        Self {
            tool: "mcumgr".into(),
            conn_args: vec![
                "--conntype".into(),
                "serial".into(),
                "--connstring".into(),
                "dev=/dev/ipc-mcu-smp,baud=115200,mtu=512".into(),
            ],
            reboot_wait_s: 60,
        }
    }
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            backends: vec![LlmBackend {
                name: "ollama".into(),
                kind: "ollama".into(),
                base_url: "http://127.0.0.1:11434/v1".into(),
            }],
            ollama_url: "http://127.0.0.1:11434".into(),
        }
    }
}
