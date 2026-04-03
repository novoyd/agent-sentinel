use crate::types::WalletInfo;
use uuid::Uuid;

/// Trait abstracting OWS wallet operations.
/// MockBridge for day 1, CliBridge as stretch goal.
pub trait OwsBridge: Send + Sync {
    fn create_wallet(&self, name: &str, chain: &str) -> Result<WalletInfo, String>;
    fn sign_message(&self, wallet_name: &str, chain: &str, message: &str)
        -> Result<String, String>;
}

/// Mock implementation that returns fake but plausible wallet data.
pub struct MockBridge;

impl OwsBridge for MockBridge {
    fn create_wallet(&self, name: &str, chain: &str) -> Result<WalletInfo, String> {
        // Generate a plausible-looking address based on chain
        let address = match chain {
            "solana" => random_from_alphabet(
                32,
                "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz123456789",
            ),
            _ => format!("0x{}", random_from_alphabet(40, "0123456789abcdef")),
        };

        Ok(WalletInfo {
            name: name.to_string(),
            address,
            chain: chain.to_string(),
        })
    }

    fn sign_message(
        &self,
        wallet_name: &str,
        chain: &str,
        message: &str,
    ) -> Result<String, String> {
        // Return a fake signature hash
        Ok(format!(
            "mock_sig_{:x}",
            simple_hash(&format!("{wallet_name}:{chain}:{message}"))
        ))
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
    s.bytes().fold(0u64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u64))
}
