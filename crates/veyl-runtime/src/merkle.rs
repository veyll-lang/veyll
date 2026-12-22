//! Persistent copy-on-write Merkle State Tree (BLAKE3) for O(1) timeline forks.

use crate::hash::hash_state_value;
use crate::store::{StateHash, StateValue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Persistent binary radix/trie Merkle tree keyed by state name.
/// Structural sharing via `Arc` makes cloning/forking O(1) and updates O(log N) / O(key_bits).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MerkleTree {
    root: Option<Arc<MerkleNode>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum MerkleNode {
    Leaf {
        key_hash: [u8; 32],
        key: String,
        value: StateValue,
        hash: [u8; 32],
    },
    Branch {
        bit_pos: u16,
        left: Arc<MerkleNode>,
        right: Arc<MerkleNode>,
        hash: [u8; 32],
    },
}

/// Inclusion proof for a single state key against a Merkle root.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MerkleProof {
    pub key: String,
    /// (went_right, bit_pos, sibling_hash)
    pub siblings: Vec<(bool, u16, [u8; 32])>,
}

impl MerkleNode {
    fn hash(&self) -> [u8; 32] {
        match self {
            MerkleNode::Leaf { hash, .. } => *hash,
            MerkleNode::Branch { hash, .. } => *hash,
        }
    }
}

fn leaf_hash(key: &str, value: &StateValue) -> [u8; 32] {
    let val_hash = hash_state_value(value);
    let mut h = blake3::Hasher::new();
    h.update(b"VYL_LEAF:");
    h.update(&(key.len() as u64).to_le_bytes());
    h.update(key.as_bytes());
    h.update(&val_hash);
    *h.finalize().as_bytes()
}

fn branch_hash(bit_pos: u16, left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    h.update(b"VYL_NODE:");
    h.update(&bit_pos.to_le_bytes());
    h.update(left);
    h.update(right);
    *h.finalize().as_bytes()
}

fn key_digest(key: &str) -> [u8; 32] {
    *blake3::hash(key.as_bytes()).as_bytes()
}

fn bit_at(digest: &[u8; 32], bit_pos: u16) -> bool {
    let byte_idx = (bit_pos / 8) as usize;
    let bit_idx = 7 - (bit_pos % 8);
    if byte_idx >= 32 {
        false
    } else {
        (digest[byte_idx] >> bit_idx) & 1 == 1
    }
}

fn first_diff_bit(a: &[u8; 32], b: &[u8; 32]) -> Option<u16> {
    for i in 0..32 {
        let diff = a[i] ^ b[i];
        if diff != 0 {
            return Some((i as u16) * 8 + diff.leading_zeros() as u16);
        }
    }
    None
}

impl MerkleTree {
    pub fn new() -> Self {
        Self { root: None }
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    pub fn root_hash(&self) -> StateHash {
        match &self.root {
            None => StateHash([0u8; 32]),
            Some(node) => StateHash(node.hash()),
        }
    }

    /// Persistent insert/update: returns a new `MerkleTree` sharing untouched subtrees via `Arc`.
    pub fn insert(&self, key: &str, value: StateValue) -> Self {
        let k_hash = key_digest(key);
        let new_root = match &self.root {
            None => Arc::new(MerkleNode::Leaf {
                key_hash: k_hash,
                key: key.to_string(),
                hash: leaf_hash(key, &value),
                value,
            }),
            Some(node) => insert_node(node, &k_hash, key, value),
        };
        Self {
            root: Some(new_root),
        }
    }

    pub fn get(&self, key: &str) -> Option<&StateValue> {
        let k_hash = key_digest(key);
        let mut cur = self.root.as_ref()?;
        loop {
            match cur.as_ref() {
                MerkleNode::Leaf {
                    key: k, value, ..
                } => {
                    if k == key {
                        return Some(value);
                    } else {
                        return None;
                    }
                }
                MerkleNode::Branch {
                    bit_pos,
                    left,
                    right,
                    ..
                } => {
                    if bit_at(&k_hash, *bit_pos) {
                        cur = right;
                    } else {
                        cur = left;
                    }
                }
            }
        }
    }

    pub fn entries(&self) -> BTreeMap<String, StateValue> {
        let mut out = BTreeMap::new();
        if let Some(root) = &self.root {
            collect_entries(root, &mut out);
        }
        out
    }

    pub fn prove(&self, key: &str) -> Option<MerkleProof> {
        let k_hash = key_digest(key);
        let mut siblings = Vec::new();
        let mut cur = self.root.as_ref()?;
        loop {
            match cur.as_ref() {
                MerkleNode::Leaf { key: k, .. } => {
                    if k == key {
                        siblings.reverse();
                        return Some(MerkleProof {
                            key: key.to_string(),
                            siblings,
                        });
                    } else {
                        return None;
                    }
                }
                MerkleNode::Branch {
                    bit_pos,
                    left,
                    right,
                    ..
                } => {
                    if bit_at(&k_hash, *bit_pos) {
                        siblings.push((true, *bit_pos, left.hash()));
                        cur = right;
                    } else {
                        siblings.push((false, *bit_pos, right.hash()));
                        cur = left;
                    }
                }
            }
        }
    }
}

impl MerkleProof {
    /// Verify that `(key, value)` belongs to the Merkle root.
    pub fn verify(&self, root: StateHash, key: &str, value: &StateValue) -> bool {
        if self.key != key {
            return false;
        }
        let mut cur_hash = leaf_hash(key, value);
        for &(went_right, bit_pos, sibling_hash) in &self.siblings {
            cur_hash = if went_right {
                branch_hash(bit_pos, &sibling_hash, &cur_hash)
            } else {
                branch_hash(bit_pos, &cur_hash, &sibling_hash)
            };
        }
        cur_hash == root.0
    }
}

fn collect_entries(node: &MerkleNode, out: &mut BTreeMap<String, StateValue>) {
    match node {
        MerkleNode::Leaf { key, value, .. } => {
            out.insert(key.clone(), value.clone());
        }
        MerkleNode::Branch { left, right, .. } => {
            collect_entries(left, out);
            collect_entries(right, out);
        }
    }
}

fn insert_node(
    node: &Arc<MerkleNode>,
    k_hash: &[u8; 32],
    key: &str,
    value: StateValue,
) -> Arc<MerkleNode> {
    match node.as_ref() {
        MerkleNode::Leaf {
            key_hash: existing_hash,
            key: existing_key,
            ..
        } => {
            if existing_key == key {
                return Arc::new(MerkleNode::Leaf {
                    key_hash: *k_hash,
                    key: key.to_string(),
                    hash: leaf_hash(key, &value),
                    value,
                });
            }
            let bit_pos = first_diff_bit(existing_hash, k_hash).unwrap_or(0);
            let new_leaf = Arc::new(MerkleNode::Leaf {
                key_hash: *k_hash,
                key: key.to_string(),
                hash: leaf_hash(key, &value),
                value,
            });
            let (left, right) = if bit_at(k_hash, bit_pos) {
                (Arc::clone(node), new_leaf)
            } else {
                (new_leaf, Arc::clone(node))
            };
            let h = branch_hash(bit_pos, &left.hash(), &right.hash());
            Arc::new(MerkleNode::Branch {
                bit_pos,
                left,
                right,
                hash: h,
            })
        }
        MerkleNode::Branch {
            bit_pos,
            left,
            right,
            ..
        } => {
            // Find any representative key_hash in this subtree? Wait:
            // In a crit-bit / radix tree, if k_hash diverges *above* bit_pos, we must split above!
            // Let's check divergence against leftmost leaf hash.
            let rep = rep_key_hash(node);
            if let Some(diff_bit) = first_diff_bit(&rep, k_hash) {
                if diff_bit < *bit_pos {
                    let new_leaf = Arc::new(MerkleNode::Leaf {
                        key_hash: *k_hash,
                        key: key.to_string(),
                        hash: leaf_hash(key, &value),
                        value,
                    });
                    let (l, r) = if bit_at(k_hash, diff_bit) {
                        (Arc::clone(node), new_leaf)
                    } else {
                        (new_leaf, Arc::clone(node))
                    };
                    let h = branch_hash(diff_bit, &l.hash(), &r.hash());
                    return Arc::new(MerkleNode::Branch {
                        bit_pos: diff_bit,
                        left: l,
                        right: r,
                        hash: h,
                    });
                }
            }

            if bit_at(k_hash, *bit_pos) {
                let new_right = insert_node(right, k_hash, key, value);
                let h = branch_hash(*bit_pos, &left.hash(), &new_right.hash());
                Arc::new(MerkleNode::Branch {
                    bit_pos: *bit_pos,
                    left: Arc::clone(left),
                    right: new_right,
                    hash: h,
                })
            } else {
                let new_left = insert_node(left, k_hash, key, value);
                let h = branch_hash(*bit_pos, &new_left.hash(), &right.hash());
                Arc::new(MerkleNode::Branch {
                    bit_pos: *bit_pos,
                    left: new_left,
                    right: Arc::clone(right),
                    hash: h,
                })
            }
        }
    }
}

fn rep_key_hash(node: &MerkleNode) -> [u8; 32] {
    match node {
        MerkleNode::Leaf { key_hash, .. } => *key_hash,
        MerkleNode::Branch { left, .. } => rep_key_hash(left),
    }
}
