use crate::types::WalletInfo;
use std::collections::BTreeMap;
use uuid::Uuid;

/// Full OWS lifecycle trait.
/// Covers wallet creation, signing, policy, key management, and cleanup.
pub trait OwsBridge: Send + Sync {
    fn create_wallet(&self, name: &str, chain: &str) -> Result<WalletInfo, String>;
    fn delete_wallet(&self, name: &str) -> Result<(), String>;
    fn sign_message(&self, wallet_name: &str, chain: &str, message: &str) -> Result<String, String>;
    fn pay_request(
        &self,
        wallet_name: &str,
        url: &str,
        method: &str,
        body: Option<&str>,
    ) -> Result<String, String>;
    fn fund_balance(&self, wallet_name: &str, chain: &str) -> Result<String, String>;
    fn create_policy(&self, policy_id: &str, chain_ids: &[&str]) -> Result<String, String>;
    fn delete_policy(&self, policy_id: &str) -> Result<(), String>;
    fn create_api_key(
        &self,
        name: &str,
        wallet_name: &str,
        policy_id: &str,
        expires_at: Option<&str>,
    ) -> Result<KeyInfo, String>;
    fn revoke_api_key(&self, key_id: &str) -> Result<(), String>;
}

/// Info returned when an API key is created.
#[derive(Debug, Clone)]
pub struct KeyInfo {
    pub id: String,
}

// ---------------------------------------------------------------------------
// MockBridge
// ---------------------------------------------------------------------------

pub struct MockBridge;

impl OwsBridge for MockBridge {
    fn create_wallet(&self, name: &str, chain: &str) -> Result<WalletInfo, String> {
        let address = match chain {
            "solana" => random_from_alphabet(
                32,
                "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz123456789",
            ),
            _ => format!("0x{}", random_from_alphabet(40, "0123456789abcdef")),
        };
        let mut addresses_by_chain = BTreeMap::new();
        addresses_by_chain.insert(
            "solana".to_string(),
            random_from_alphabet(
                32,
                "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz123456789",
            ),
        );
        addresses_by_chain.insert(
            "base".to_string(),
            format!("0x{}", random_from_alphabet(40, "0123456789abcdef")),
        );
        Ok(WalletInfo {
            name: name.to_string(),
            address,
            chain: chain.to_string(),
            addresses_by_chain,
        })
    }

    fn delete_wallet(&self, _name: &str) -> Result<(), String> {
        Ok(())
    }

    fn sign_message(&self, wallet_name: &str, chain: &str, message: &str) -> Result<String, String> {
        Ok(format!(
            "mock_sig_{:x}",
            simple_hash(&format!("{wallet_name}:{chain}:{message}"))
        ))
    }

    fn pay_request(
        &self,
        wallet_name: &str,
        url: &str,
        method: &str,
        body: Option<&str>,
    ) -> Result<String, String> {
        Ok(format!(
            "mock_x402_payment wallet={wallet_name} method={} url={} body={}",
            method,
            url,
            body.unwrap_or("<empty>")
        ))
    }

    fn fund_balance(&self, wallet_name: &str, chain: &str) -> Result<String, String> {
        Ok(format!(
            "Mock balance snapshot for wallet={wallet_name} chain={chain}\nSOL: 0.50\nUSDC: 12.00"
        ))
    }

    fn create_policy(&self, policy_id: &str, _chain_ids: &[&str]) -> Result<String, String> {
        Ok(format!("mock_policy_{}", policy_id))
    }

    fn delete_policy(&self, _policy_id: &str) -> Result<(), String> {
        Ok(())
    }

    fn create_api_key(
        &self,
        _name: &str,
        _wallet_name: &str,
        _policy_id: &str,
        _expires_at: Option<&str>,
    ) -> Result<KeyInfo, String> {
        Ok(KeyInfo {
            id: Uuid::new_v4().to_string(),
        })
    }

    fn revoke_api_key(&self, _key_id: &str) -> Result<(), String> {
        Ok(())
    }
}

fn random_from_alphabet(len: usize, alphabet: &str) -> String {
    let seed = Uuid::new_v4().simple().to_string();
    let chars: Vec<char> = alphabet.chars().collect();
    seed.bytes()
        .cycle()
        .take(len)
        .map(|byte| chars[(byte as usize) % chars.len()])
        .collect()
}

fn simple_hash(s: &str) -> u64 {
    s.bytes()
        .fold(0u64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u64))
}

// ---------------------------------------------------------------------------
// CliBridge - real OWS CLI integration
// ---------------------------------------------------------------------------

pub struct CliBridge {
    ows_bin: String,
}

impl CliBridge {
    pub fn new() -> Result<Self, String> {
        let home = std::env::var("HOME").map_err(|_| "HOME not set".to_string())?;
        let ows_path = format!("{}/.ows/bin/ows", home);
        if !std::path::Path::new(&ows_path).exists() {
            return Err(format!("OWS CLI not found at {}", ows_path));
        }
        Ok(Self { ows_bin: ows_path })
    }

    fn run_command(&self, args: &[&str]) -> Result<String, String> {
        let output = std::process::Command::new(&self.ows_bin)
            .args(args)
            .output()
            .map_err(|e| format!("Failed to run ows: {}", e))?;

        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(format!("ows command failed: {}", stderr))
        }
    }

    fn run_owned_command<S: AsRef<std::ffi::OsStr>>(&self, args: &[S]) -> Result<String, String> {
        let output = std::process::Command::new(&self.ows_bin)
            .args(args)
            .output()
            .map_err(|e| format!("Failed to run ows: {}", e))?;

        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(format!("ows command failed: {}", stderr))
        }
    }

    fn is_not_found_error(error: &str) -> bool {
        let lower = error.to_ascii_lowercase();
        lower.contains("not found") || lower.contains("no such")
    }

    fn extract_chain_address(output: &str, chain: &str) -> Option<String> {
        let prefix = format!("{chain}:");
        output.lines().find_map(|line| {
            if !line.contains(&prefix) {
                return None;
            }

            line.split(['\u{2192}', '>'])
                .nth(1)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned)
        })
    }

    fn extract_address_after_arrow(line: &str) -> Option<String> {
        line.split(['\u{2192}', '>'])
            .nth(1)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
    }

    fn extract_known_addresses(output: &str) -> BTreeMap<String, String> {
        let mut addresses = BTreeMap::new();

        for line in output.lines().map(str::trim) {
            if let Some(address) = line
                .contains("solana:")
                .then(|| Self::extract_address_after_arrow(line))
                .flatten()
            {
                addresses.entry("solana".to_string()).or_insert(address);
            }

            if let Some(address) = (line.contains("eip155:8453")
                || line.to_ascii_lowercase().starts_with("base"))
                .then(|| Self::extract_address_after_arrow(line))
                .flatten()
            {
                addresses.entry("base".to_string()).or_insert(address);
            }
        }

        addresses
    }

    fn extract_key_id(output: &str) -> Option<String> {
        output
            .split_whitespace()
            .find_map(|token| {
                let candidate = token.trim_matches(|c: char| !c.is_ascii_hexdigit() && c != '-');
                uuid::Uuid::parse_str(candidate).ok().map(|_| candidate.to_string())
            })
    }

    /// Write a temporary policy JSON file and return its path.
    fn write_policy_file(&self, policy_id: &str, chain_ids: &[&str]) -> Result<String, String> {
        let chains_json: Vec<String> = chain_ids.iter().map(|c| format!("\"{}\"", c)).collect();
        let now = chrono::Utc::now().to_rfc3339();
        let json = format!(
            r#"{{"id":"{}","name":"Agent Sentinel policy","version":1,"created_at":"{}","rules":[{{"type":"allowed_chains","chain_ids":[{}]}}],"executable":null,"config":null,"action":"deny"}}"#,
            policy_id,
            now,
            chains_json.join(",")
        );
        let path = format!("/tmp/sentinel-policy-{}-{}.json", policy_id, Uuid::new_v4());
        std::fs::write(&path, &json).map_err(|e| format!("Failed to write policy file: {}", e))?;
        Ok(path)
    }
}

impl OwsBridge for CliBridge {
    fn create_wallet(&self, name: &str, chain: &str) -> Result<WalletInfo, String> {
        // Delete existing wallet with this name first (idempotent)
        let _ = self.run_command(&["wallet", "delete", "--wallet", name, "--confirm"]);

        let output = self.run_command(&["wallet", "create", "--name", name])?;

        let mut addresses_by_chain = Self::extract_known_addresses(&output);
        let address = Self::extract_chain_address(&output, chain)
            .or_else(|| addresses_by_chain.get(chain).cloned())
            .unwrap_or_else(|| "unknown".to_string());
        addresses_by_chain
            .entry(chain.to_string())
            .or_insert_with(|| address.clone());

        Ok(WalletInfo {
            name: name.to_string(),
            address,
            chain: chain.to_string(),
            addresses_by_chain,
        })
    }

    fn delete_wallet(&self, name: &str) -> Result<(), String> {
        match self.run_command(&["wallet", "delete", "--wallet", name, "--confirm"]) {
            Ok(_) => Ok(()),
            Err(error) if Self::is_not_found_error(&error) => Ok(()),
            Err(error) => Err(error),
        }?;
        Ok(())
    }

    fn sign_message(&self, wallet_name: &str, chain: &str, message: &str) -> Result<String, String> {
        self.run_command(&[
            "sign", "message",
            "--wallet", wallet_name,
            "--chain", chain,
            "--message", message,
        ])
    }

    fn pay_request(
        &self,
        wallet_name: &str,
        url: &str,
        method: &str,
        body: Option<&str>,
    ) -> Result<String, String> {
        let mut args = vec![
            "pay".to_string(),
            "request".to_string(),
            url.to_string(),
            "--wallet".to_string(),
            wallet_name.to_string(),
            "--method".to_string(),
            method.to_string(),
            "--no-passphrase".to_string(),
        ];

        if let Some(body) = body {
            args.push("--body".to_string());
            args.push(body.to_string());
        }

        self.run_owned_command(&args)
    }

    fn fund_balance(&self, wallet_name: &str, chain: &str) -> Result<String, String> {
        self.run_command(&["fund", "balance", "--wallet", wallet_name, "--chain", chain])
    }

    fn create_policy(&self, policy_id: &str, chain_ids: &[&str]) -> Result<String, String> {
        // Delete existing policy first (idempotent)
        let _ = self.run_command(&["policy", "delete", "--id", policy_id, "--confirm"]);

        let file_path = self.write_policy_file(policy_id, chain_ids)?;
        let output = self.run_command(&["policy", "create", "--file", &file_path]);
        let _ = std::fs::remove_file(&file_path);

        output
    }

    fn delete_policy(&self, policy_id: &str) -> Result<(), String> {
        match self.run_command(&["policy", "delete", "--id", policy_id, "--confirm"]) {
            Ok(_) => Ok(()),
            Err(error) if Self::is_not_found_error(&error) => Ok(()),
            Err(error) => Err(error),
        }?;
        Ok(())
    }

    fn create_api_key(
        &self,
        name: &str,
        wallet_name: &str,
        policy_id: &str,
        expires_at: Option<&str>,
    ) -> Result<KeyInfo, String> {
        let mut args = vec![
            "key", "create",
            "--name", name,
            "--wallet", wallet_name,
            "--policy", policy_id,
        ];
        if let Some(expires_at) = expires_at {
            args.push("--expires-at");
            args.push(expires_at);
        }

        let output = self.run_command(&args)?;

        let id = Self::extract_key_id(&output).ok_or_else(|| {
            format!("Could not parse API key ID from ows output: {}", output)
        })?;

        Ok(KeyInfo {
            id,
        })
    }

    fn revoke_api_key(&self, key_id: &str) -> Result<(), String> {
        match self.run_command(&["key", "revoke", "--id", key_id, "--confirm"]) {
            Ok(_) => Ok(()),
            Err(error) if Self::is_not_found_error(&error) => Ok(()),
            Err(error) => Err(error),
        }?;
        Ok(())
    }
}
