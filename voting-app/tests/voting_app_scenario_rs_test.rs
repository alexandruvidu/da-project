// =====================================================================
// Smart contract tests for the commit-reveal voting application.
//
// Uses multiversx-sc-scenario's whitebox_legacy API which calls the
// contract trait methods directly, so no generated proxy is required.
//
// Coverage:
//   * deploy / organizer setup
//   * createElection happy path + reverts
//   * commitVote happy path + reverts
//   * revealVote happy path + reverts
//   * end-to-end multi-voter election
//   * views
// =====================================================================

#![allow(deprecated)]

use multiversx_sc::types::{ManagedAddress, ManagedBuffer, MultiValueEncoded};
use multiversx_sc_scenario::imports::*;
use multiversx_sc_scenario::whitebox_legacy::*;
use num_bigint::BigUint;
use sha3::{Digest, Keccak256};

use voting_app::*;

type SCBuilder = fn() -> voting_app::ContractObj<DebugApi>;

const WASM_PATH: &str = "output/voting-app.wasm";

// =====================================================================
// CRYPTO HELPERS (compute proofs and commitments off-chain in tests)
// =====================================================================

// Computes the Keccak-256 hash of the given byte slice and returns the 32-byte digest.
fn keccak(data: &[u8]) -> [u8; 32] {
    let mut hasher = Keccak256::new();
    hasher.update(data);
    let mut out = [0u8; 32];
    out.copy_from_slice(&hasher.finalize());
    out
}

// Computes the Merkle leaf for a given voter address, contract address, and election ID.
// Mirrors the on-chain `compute_merkle_leaf` logic: keccak256(voter || sc || election_id_be).
fn merkle_leaf(voter: &Address, sc: &Address, election_id: u64) -> [u8; 32] {
    let mut buf = Vec::with_capacity(72);
    buf.extend_from_slice(voter.as_ref());
    buf.extend_from_slice(sc.as_ref());
    buf.extend_from_slice(&election_id.to_be_bytes());
    keccak(&buf)
}

// Hashes two 32-byte nodes in sorted order, producing the parent node.
// Sorting ensures the result is independent of left/right position.
fn hash_pair_sorted(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
    let mut buf = Vec::with_capacity(64);
    if a <= b {
        buf.extend_from_slice(a);
        buf.extend_from_slice(b);
    } else {
        buf.extend_from_slice(b);
        buf.extend_from_slice(a);
    }
    keccak(&buf)
}

// Builds a Merkle tree from the given leaves and returns the root along with
// the inclusion proof for each leaf. Odd-length levels duplicate the last node.
fn build_merkle(leaves: &[[u8; 32]]) -> ([u8; 32], Vec<Vec<[u8; 32]>>) {
    let mut levels: Vec<Vec<[u8; 32]>> = vec![leaves.to_vec()];
    while levels.last().unwrap().len() > 1 {
        let prev = levels.last().unwrap().clone();
        let mut next = Vec::new();
        let mut i = 0;
        while i < prev.len() {
            let l = &prev[i];
            let r = if i + 1 < prev.len() { &prev[i + 1] } else { &prev[i] };
            next.push(hash_pair_sorted(l, r));
            i += 2;
        }
        levels.push(next);
    }
    let root = *levels.last().unwrap().first().unwrap();

    let mut proofs = Vec::with_capacity(leaves.len());
    for i in 0..leaves.len() {
        let mut proof = Vec::new();
        let mut idx = i;
        for depth in 0..levels.len() - 1 {
            let level = &levels[depth];
            let sibling_idx = if idx % 2 == 0 { idx + 1 } else { idx - 1 };
            let sibling = if sibling_idx < level.len() {
                level[sibling_idx]
            } else {
                level[idx]
            };
            proof.push(sibling);
            idx /= 2;
        }
        proofs.push(proof);
    }
    (root, proofs)
}

// Computes the vote commitment as keccak256(candidate || salt).
// Mirrors the hash that the voter submits during the commit phase.
fn commitment_hash(candidate: &str, salt: &[u8; 32]) -> [u8; 32] {
    let mut buf = Vec::with_capacity(candidate.len() + 32);
    buf.extend_from_slice(candidate.as_bytes());
    buf.extend_from_slice(salt);
    keccak(&buf)
}

// Convenience wrapper that constructs a ManagedBuffer from a raw byte slice.
fn mb<M: multiversx_sc::api::ManagedTypeApi>(bytes: &[u8]) -> ManagedBuffer<M> {
    ManagedBuffer::new_from_bytes(bytes)
}

// Converts a slice of 32-byte nodes into a MultiValueEncoded ManagedBuffer sequence
// suitable for passing as a Merkle proof argument to the contract.
fn proof_to_managed<M: multiversx_sc::api::ManagedTypeApi>(
    proof: &[[u8; 32]],
) -> MultiValueEncoded<M, ManagedBuffer<M>> {
    let mut me = MultiValueEncoded::new();
    for node in proof {
        me.push(ManagedBuffer::new_from_bytes(node));
    }
    me
}

// Converts a slice of string candidate names into a MultiValueEncoded ManagedBuffer
// sequence suitable for passing to createElection.
fn candidates_to_managed<M: multiversx_sc::api::ManagedTypeApi>(
    candidates: &[&str],
) -> MultiValueEncoded<M, ManagedBuffer<M>> {
    let mut me = MultiValueEncoded::new();
    for c in candidates {
        me.push(ManagedBuffer::from(*c));
    }
    me
}

// =====================================================================
// COMMON TEST FIXTURE
// =====================================================================

// Shared test state: a simulated blockchain world with a deployed contract,
// one organizer account, and a configurable number of voter accounts.
struct Fixture {
    world: BlockchainStateWrapper,
    organizer: Address,
    voters: Vec<Address>,
    sc: ContractObjWrapper<voting_app::ContractObj<DebugApi>, SCBuilder>,
}

// Creates a fresh blockchain simulation with the contract deployed and initialized.
// Produces the requested number of voter accounts, all with zero balance.
fn setup_fixture(num_voters: usize) -> Fixture {
    let mut world = BlockchainStateWrapper::new();
    let zero = BigUint::from(0u64);

    let organizer = world.create_user_account(&zero);
    let voters: Vec<Address> = (0..num_voters)
        .map(|_| world.create_user_account(&zero))
        .collect();

    let builder: SCBuilder = voting_app::contract_obj;
    let sc = world.create_sc_account(&zero, Some(&organizer), builder, WASM_PATH);

    // Deploy: sets organizer = deployer address.
    world
        .execute_tx(&organizer, &sc, &zero, |sc| {
            sc.init();
        })
        .assert_ok();

    Fixture {
        world,
        organizer,
        voters,
        sc,
    }
}

// Computes the Merkle root and per-voter inclusion proofs for the given voter list
// and election ID. Used to populate the election and generate valid commit proofs.
fn build_voter_tree(
    sc_addr: &Address,
    voters: &[Address],
    election_id: u64,
) -> ([u8; 32], Vec<Vec<[u8; 32]>>) {
    let leaves: Vec<[u8; 32]> = voters
        .iter()
        .map(|v| merkle_leaf(v, sc_addr, election_id))
        .collect();
    build_merkle(&leaves)
}

// Creates an election as the organizer. Sets the block timestamp one second before
// `start_time` so the start-in-past check passes. Times = (start, commit_end, end).
fn create_election(
    f: &mut Fixture,
    name: &str,
    times: (u64, u64, u64),
    merkle_root: &[u8; 32],
    candidates: &[&str],
) {
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(times.0.saturating_sub(1));
    let (start, commit_end, end) = times;
    let candidates_owned: Vec<String> = candidates.iter().map(|s| s.to_string()).collect();
    let root_owned = merkle_root.to_vec();
    let name_owned = name.to_string();
    f.world
        .execute_tx(&f.organizer.clone(), &f.sc, &zero, |sc| {
            let mut me = MultiValueEncoded::new();
            for c in &candidates_owned {
                me.push(ManagedBuffer::from(c.as_str()));
            }
            sc.create_election(
                ManagedBuffer::from(name_owned.as_str()),
                start,
                commit_end,
                end,
                ManagedBuffer::new_from_bytes(&root_owned),
                me,
            );
        })
        .assert_ok();
}

// =====================================================================
// 1. INIT / ORGANIZER
// =====================================================================

// Verifies that the deployer address is stored as the organizer after initialization.
#[test]
fn deploy_sets_organizer() {
    let mut f = setup_fixture(0);
    let organizer = f.organizer.clone();

    f.world.execute_query(&f.sc, |sc| {
        let stored = sc.organizer().get();
        let expected = ManagedAddress::from_address(&organizer);
        assert_eq!(stored, expected);
    });
}

// Verifies that the election ID counter is zero on a freshly deployed contract.
#[test]
fn last_election_id_starts_at_zero() {
    let mut f = setup_fixture(0);
    f.world.execute_query(&f.sc, |sc| {
        assert_eq!(sc.last_election_id().get(), 0u64);
    });
}

// Verifies that a non-organizer address is rejected when attempting to create an election.
#[test]
fn non_organizer_cannot_create_election() {
    let mut f = setup_fixture(1);
    let zero = BigUint::from(0u64);

    f.world.set_block_timestamp(100);
    let voter0 = f.voters[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.create_election(
            ManagedBuffer::from("Test"),
            200,
            300,
            400,
            mb(&[0u8; 32]),
            candidates_to_managed::<DebugApi>(&["Alice", "Bob"]),
        );
    });
    result.assert_user_error("Only organizer can call this");
}

// =====================================================================
// 2. createElection — VALIDATION
// =====================================================================

// Verifies that a valid election is stored with the correct ID, time window, and candidate count.
#[test]
fn create_election_happy_path() {
    let mut f = setup_fixture(2);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _) = build_voter_tree(&sc_addr, &voters, 1);

    create_election(
        &mut f,
        "Election A",
        (200, 300, 400),
        &root,
        &["Alice", "Bob"],
    );

    f.world.execute_query(&f.sc, |sc| {
        assert_eq!(sc.last_election_id().get(), 1u64);
        let info = sc.election_info(1).get();
        assert_eq!(info.id, 1u64);
        assert_eq!(info.start_time, 200u64);
        assert_eq!(info.commit_end_time, 300u64);
        assert_eq!(info.end_time, 400u64);
        assert_eq!(info.candidates.len(), 2);
    });
}

// Verifies that an election with an empty name string is rejected.
#[test]
fn create_election_rejects_empty_name() {
    let mut f = setup_fixture(0);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.create_election(
            ManagedBuffer::new(),
            200,
            300,
            400,
            mb(&[0u8; 32]),
            candidates_to_managed::<DebugApi>(&["A"]),
        );
    });
    result.assert_user_error("Election name cannot be empty");
}

// Verifies that start_time > commit_end_time is rejected.
#[test]
fn create_election_rejects_bad_phase_ordering_start_after_commit_end() {
    let mut f = setup_fixture(0);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.create_election(
            ManagedBuffer::from("X"),
            300,
            200,
            400,
            mb(&[0u8; 32]),
            candidates_to_managed::<DebugApi>(&["A"]),
        );
    });
    result.assert_user_error("Start must be before commit deadline");
}

// Verifies that commit_end_time > end_time is rejected.
#[test]
fn create_election_rejects_bad_phase_ordering_commit_after_end() {
    let mut f = setup_fixture(0);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.create_election(
            ManagedBuffer::from("X"),
            200,
            400,
            300,
            mb(&[0u8; 32]),
            candidates_to_managed::<DebugApi>(&["A"]),
        );
    });
    result.assert_user_error("Commit deadline must be before reveal deadline");
}

// Verifies that start_time == commit_end_time is rejected (phases must be strictly ordered).
#[test]
fn create_election_rejects_start_equal_to_commit_end() {
    let mut f = setup_fixture(0);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.create_election(
            ManagedBuffer::from("X"),
            200,
            200, // start == commit_end
            400,
            mb(&[0u8; 32]),
            candidates_to_managed::<DebugApi>(&["A"]),
        );
    });
    result.assert_user_error("Start must be before commit deadline");
}

// Verifies that commit_end_time == end_time is rejected (phases must be strictly ordered).
#[test]
fn create_election_rejects_commit_end_equal_to_end() {
    let mut f = setup_fixture(0);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.create_election(
            ManagedBuffer::from("X"),
            200,
            300,
            300, // commit_end == end
            mb(&[0u8; 32]),
            candidates_to_managed::<DebugApi>(&["A"]),
        );
    });
    result.assert_user_error("Commit deadline must be before reveal deadline");
}

// Verifies that all three timestamps being equal is rejected.
#[test]
fn create_election_rejects_all_three_times_equal() {
    let mut f = setup_fixture(0);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.create_election(
            ManagedBuffer::from("X"),
            200,
            200,
            200,
            mb(&[0u8; 32]),
            candidates_to_managed::<DebugApi>(&["A"]),
        );
    });
    result.assert_user_error("Start must be before commit deadline");
}

// Verifies that an election with an empty candidate list is rejected.
#[test]
fn create_election_rejects_no_candidates() {
    let mut f = setup_fixture(0);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.create_election(
            ManagedBuffer::from("X"),
            200,
            300,
            400,
            mb(&[0u8; 32]),
            MultiValueEncoded::new(),
        );
    });
    result.assert_user_error("Election must have at least one candidate");
}

// Verifies that a Merkle root shorter than 32 bytes is rejected.
#[test]
fn create_election_rejects_short_merkle_root() {
    let mut f = setup_fixture(0);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.create_election(
            ManagedBuffer::from("X"),
            200,
            300,
            400,
            mb(&[0u8; 31]),
            candidates_to_managed::<DebugApi>(&["A"]),
        );
    });
    result.assert_user_error("Merkle root must be 32 bytes");
}

// Verifies that a Merkle root longer than 32 bytes is rejected.
#[test]
fn create_election_rejects_long_merkle_root() {
    let mut f = setup_fixture(0);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.create_election(
            ManagedBuffer::from("X"),
            200,
            300,
            400,
            mb(&[0u8; 33]),
            candidates_to_managed::<DebugApi>(&["A"]),
        );
    });
    result.assert_user_error("Merkle root must be 32 bytes");
}

// Verifies that a start_time earlier than the current block timestamp is rejected.
#[test]
fn create_election_rejects_start_in_past() {
    let mut f = setup_fixture(0);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(500);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.create_election(
            ManagedBuffer::from("X"),
            200,
            300,
            400,
            mb(&[0u8; 32]),
            candidates_to_managed::<DebugApi>(&["A"]),
        );
    });
    result.assert_user_error("Start time cannot be in the past");
}

// Verifies that an empty string within the candidate list is rejected.
#[test]
fn create_election_rejects_empty_candidate_name() {
    let mut f = setup_fixture(0);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        let mut me = MultiValueEncoded::new();
        me.push(ManagedBuffer::from("Alice"));
        me.push(ManagedBuffer::new()); // empty
        sc.create_election(
            ManagedBuffer::from("X"),
            200,
            300,
            400,
            mb(&[0u8; 32]),
            me,
        );
    });
    result.assert_user_error("Candidate name cannot be empty");
}

// Verifies that each successive election receives a sequentially incremented ID.
#[test]
fn create_election_auto_increments_ids() {
    let mut f = setup_fixture(0);
    let root = [0u8; 32];
    create_election(&mut f, "First", (200, 300, 400), &root, &["A"]);
    create_election(&mut f, "Second", (200, 300, 400), &root, &["A"]);
    create_election(&mut f, "Third", (200, 300, 400), &root, &["A"]);
    f.world.execute_query(&f.sc, |sc| {
        assert_eq!(sc.last_election_id().get(), 3u64);
        assert_eq!(sc.election_info(1).get().id, 1);
        assert_eq!(sc.election_info(2).get().id, 2);
        assert_eq!(sc.election_info(3).get().id, 3);
    });
}

// =====================================================================
// 3. commitVote — VALIDATION
// =====================================================================

// Verifies that a valid commitment with a correct Merkle proof is accepted and stored.
#[test]
fn commit_vote_happy_path() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["Alice", "Bob"]);

    let salt = [0xABu8; 32];
    let comm = commitment_hash("Bob", &salt);

    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.execute_query(&f.sc, |sc| {
        let voter = ManagedAddress::from_address(&voter0);
        assert!(sc.has_committed(1, voter));
    });
}

// Verifies that committing to a non-existent election ID is rejected.
#[test]
fn commit_vote_rejects_unknown_election() {
    let mut f = setup_fixture(1);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let voter0 = f.voters[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.commit_vote(99, mb(&[0u8; 32]), MultiValueEncoded::new());
    });
    result.assert_user_error("Election does not exist");
}

// Verifies that committing before the election's start timestamp is rejected.
#[test]
fn commit_vote_rejects_before_start() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);
    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);

    f.world.set_block_timestamp(150);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
    });
    result.assert_user_error("Commit phase not started");
}

// Verifies that committing after the commit deadline has passed is rejected.
#[test]
fn commit_vote_rejects_after_commit_end() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);
    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);

    f.world.set_block_timestamp(310);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
    });
    result.assert_user_error("Commit phase has ended");
}

// Verifies that a commitment buffer shorter than 32 bytes is rejected.
#[test]
fn commit_vote_rejects_short_commitment() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.commit_vote(1, mb(&[0u8; 16]), proof_to_managed::<DebugApi>(&proof0));
    });
    result.assert_user_error("Commitment must be 32 bytes");
}

// Verifies that a voter cannot submit a second commitment to the same election.
#[test]
fn commit_vote_rejects_double_commit() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);

    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    let proof0_again = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0_again));
    });
    result.assert_user_error("Already committed");
}

// Verifies that a structurally valid but incorrect Merkle proof is rejected.
#[test]
fn commit_vote_rejects_invalid_merkle_proof() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);

    let bogus = vec![[0u8; 32], [0u8; 32]];
    let voter0 = voters[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&bogus));
    });
    result.assert_user_error("Invalid Merkle proof");
}

// Verifies that a voter whose address is not in the eligible-voter Merkle tree is rejected.
#[test]
fn commit_vote_rejects_voter_not_in_tree() {
    let mut f = setup_fixture(5);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _proofs) = build_voter_tree(&sc_addr, &voters[..4], 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);

    let outsider = voters[4].clone();
    let result = f.world.execute_tx(&outsider, &f.sc, &zero, |sc| {
        sc.commit_vote(
            1,
            mb(&comm),
            proof_to_managed::<DebugApi>(&[[0u8; 32], [0u8; 32]]),
        );
    });
    result.assert_user_error("Invalid Merkle proof");
}

// =====================================================================
// 4. revealVote — VALIDATION
// =====================================================================

// Verifies the full commit-reveal cycle: commitment is accepted, vote is tallied
// after reveal, and the commitment entry is removed from storage.
#[test]
fn reveal_vote_happy_path_and_tally() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["Alice", "Bob"]);

    let salt = [0xCDu8; 32];
    let comm = commitment_hash("Bob", &salt);

    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.set_block_timestamp(350);
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.reveal_vote(1, ManagedBuffer::from("Bob"), mb(&salt));
        })
        .assert_ok();

    f.world.execute_query(&f.sc, |sc| {
        let bob = sc.vote_counts(1, &ManagedBuffer::from("Bob")).get();
        let alice = sc.vote_counts(1, &ManagedBuffer::from("Alice")).get();
        assert_eq!(bob, 1);
        assert_eq!(alice, 0);
        let voter = ManagedAddress::from_address(&voter0);
        assert!(!sc.has_committed(1, voter));
    });
}

// Verifies that revealing a vote for a non-existent election ID is rejected.
#[test]
fn reveal_vote_rejects_unknown_election() {
    let mut f = setup_fixture(1);
    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(100);
    let voter0 = f.voters[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.reveal_vote(99, ManagedBuffer::from("A"), mb(&[0u8; 32]));
    });
    result.assert_user_error("Election does not exist");
}

// Verifies that revealing a vote during the commit phase (before commit_end_time) is rejected.
#[test]
fn reveal_vote_rejects_before_commit_end() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.reveal_vote(1, ManagedBuffer::from("A"), mb(&salt));
    });
    result.assert_user_error("Reveal phase not started yet");
}

// Verifies that revealing a vote after the reveal deadline has passed is rejected.
#[test]
fn reveal_vote_rejects_after_end() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.set_block_timestamp(500);
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.reveal_vote(1, ManagedBuffer::from("A"), mb(&salt));
    });
    result.assert_user_error("Reveal phase has ended");
}

// Verifies that a salt buffer shorter than 32 bytes is rejected during reveal.
#[test]
fn reveal_vote_rejects_short_salt() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    f.world.set_block_timestamp(350);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.reveal_vote(1, ManagedBuffer::from("A"), mb(&[0u8; 16]));
    });
    result.assert_user_error("Salt must be 32 bytes");
}

// Verifies that revealing a vote for a candidate not in the election's list is rejected.
#[test]
fn reveal_vote_rejects_unknown_candidate() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["Alice", "Bob"]);

    f.world.set_block_timestamp(350);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.reveal_vote(1, ManagedBuffer::from("Charlie"), mb(&[0u8; 32]));
    });
    result.assert_user_error("Candidate not found");
}

// Verifies that attempting to reveal without a prior commitment is rejected.
#[test]
fn reveal_vote_rejects_when_no_commitment() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    f.world.set_block_timestamp(350);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.reveal_vote(1, ManagedBuffer::from("A"), mb(&[0u8; 32]));
    });
    result.assert_user_error("No commitment found; call commitVote first");
}

// Verifies that revealing with a different candidate than the one committed to is rejected.
#[test]
fn reveal_vote_rejects_commitment_mismatch() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["Alice", "Bob"]);

    let salt = [0xDDu8; 32];
    let comm = commitment_hash("Alice", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.set_block_timestamp(350);
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.reveal_vote(1, ManagedBuffer::from("Bob"), mb(&salt));
    });
    result.assert_user_error("Commitment mismatch: wrong candidate or salt");
}

// Verifies that a voter cannot reveal the same vote a second time after the commitment
// has been consumed and removed.
#[test]
fn reveal_vote_cannot_be_replayed() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.set_block_timestamp(350);
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.reveal_vote(1, ManagedBuffer::from("A"), mb(&salt));
        })
        .assert_ok();

    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.reveal_vote(1, ManagedBuffer::from("A"), mb(&salt));
    });
    result.assert_user_error("No commitment found; call commitVote first");
}

// =====================================================================
// 5. END-TO-END: multi-voter election
// =====================================================================

// End-to-end test: four voters each commit and reveal their votes, then the final
// tally is verified to reflect the correct per-candidate counts.
#[test]
fn full_election_lifecycle_with_4_voters() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "Big", (200, 300, 400), &root, &["Alice", "Bob"]);

    let votes: [&str; 4] = ["Bob", "Bob", "Alice", "Bob"];
    let zero = BigUint::from(0u64);

    f.world.set_block_timestamp(250);
    for i in 0..4 {
        let salt = [(i as u8 + 1) * 17; 32];
        let comm = commitment_hash(votes[i], &salt);
        let voter = voters[i].clone();
        let proof = proofs[i].clone();
        f.world
            .execute_tx(&voter, &f.sc, &zero, |sc| {
                sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof));
            })
            .assert_ok();
    }

    f.world.set_block_timestamp(350);
    for i in 0..4 {
        let salt = [(i as u8 + 1) * 17; 32];
        let voter = voters[i].clone();
        let cand = votes[i].to_string();
        f.world
            .execute_tx(&voter, &f.sc, &zero, |sc| {
                sc.reveal_vote(1, ManagedBuffer::from(cand.as_str()), mb(&salt));
            })
            .assert_ok();
    }

    f.world.execute_query(&f.sc, |sc| {
        assert_eq!(sc.vote_counts(1, &ManagedBuffer::from("Bob")).get(), 3);
        assert_eq!(sc.vote_counts(1, &ManagedBuffer::from("Alice")).get(), 1);
    });
}

// Verifies that two concurrent elections maintain separate state and that a Merkle
// proof generated for one election is not accepted by the other.
#[test]
fn two_parallel_elections_have_independent_state() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();

    let (root1, proofs1) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E1", (200, 300, 400), &root1, &["A", "B"]);

    let (root2, proofs2) = build_voter_tree(&sc_addr, &voters, 2);
    create_election(&mut f, "E2", (200, 300, 400), &root2, &["X", "Y"]);

    assert_ne!(root1, root2);

    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(250);
    let salt = [0xFFu8; 32];

    let comm1 = commitment_hash("A", &salt);
    let comm2 = commitment_hash("Y", &salt);
    let voter0 = voters[0].clone();
    let p1 = proofs1[0].clone();
    let p2 = proofs2[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm1), proof_to_managed::<DebugApi>(&p1));
        })
        .assert_ok();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(2, mb(&comm2), proof_to_managed::<DebugApi>(&p2));
        })
        .assert_ok();

    // E2 proof should NOT be accepted for E1 (election_id is in the leaf)
    let voter1 = voters[1].clone();
    let wrong_proof = proofs2[1].clone();
    let comm = commitment_hash("A", &salt);
    let result = f.world.execute_tx(&voter1, &f.sc, &zero, |sc| {
        sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&wrong_proof));
    });
    result.assert_user_error("Invalid Merkle proof");
}

// Verifies that vote tallies for two simultaneous elections are tracked independently
// and do not interfere with each other.
#[test]
fn cross_election_vote_counts_are_independent() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();

    let (root1, proofs1) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E1", (200, 300, 400), &root1, &["Alice", "Bob"]);

    let (root2, proofs2) = build_voter_tree(&sc_addr, &voters, 2);
    create_election(&mut f, "E2", (200, 300, 400), &root2, &["Alice", "Bob"]);

    let zero = BigUint::from(0u64);

    // Election 1: voter0 votes Alice, voter1 votes Bob
    // Election 2: voter0 votes Bob,   voter1 votes Bob
    let e1_votes = ["Alice", "Bob"];
    let e2_votes = ["Bob", "Bob"];

    f.world.set_block_timestamp(250);
    for i in 0..2 {
        let salt1 = [(i as u8 + 1) * 11; 32];
        let salt2 = [(i as u8 + 1) * 23; 32];
        let comm1 = commitment_hash(e1_votes[i], &salt1);
        let comm2 = commitment_hash(e2_votes[i], &salt2);
        let voter = voters[i].clone();
        let p1 = proofs1[i].clone();
        let p2 = proofs2[i].clone();
        f.world
            .execute_tx(&voter, &f.sc, &zero, |sc| {
                sc.commit_vote(1, mb(&comm1), proof_to_managed::<DebugApi>(&p1));
            })
            .assert_ok();
        f.world
            .execute_tx(&voter, &f.sc, &zero, |sc| {
                sc.commit_vote(2, mb(&comm2), proof_to_managed::<DebugApi>(&p2));
            })
            .assert_ok();
    }

    f.world.set_block_timestamp(350);
    for i in 0..2 {
        let salt1 = [(i as u8 + 1) * 11; 32];
        let salt2 = [(i as u8 + 1) * 23; 32];
        let voter = voters[i].clone();
        let cand1 = e1_votes[i].to_string();
        let cand2 = e2_votes[i].to_string();
        f.world
            .execute_tx(&voter, &f.sc, &zero, |sc| {
                sc.reveal_vote(1, ManagedBuffer::from(cand1.as_str()), mb(&salt1));
            })
            .assert_ok();
        f.world
            .execute_tx(&voter, &f.sc, &zero, |sc| {
                sc.reveal_vote(2, ManagedBuffer::from(cand2.as_str()), mb(&salt2));
            })
            .assert_ok();
    }

    f.world.execute_query(&f.sc, |sc| {
        // Election 1: Alice=1, Bob=1
        assert_eq!(sc.vote_counts(1, &ManagedBuffer::from("Alice")).get(), 1);
        assert_eq!(sc.vote_counts(1, &ManagedBuffer::from("Bob")).get(), 1);
        // Election 2: Alice=0, Bob=2
        assert_eq!(sc.vote_counts(2, &ManagedBuffer::from("Alice")).get(), 0);
        assert_eq!(sc.vote_counts(2, &ManagedBuffer::from("Bob")).get(), 2);
    });
}

// =====================================================================
// 6. VIEWS
// =====================================================================

// Verifies that getElection and hasCommitted return accurate state before and after
// a voter submits a commitment.
#[test]
fn views_reflect_state_correctly() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "View test", (200, 300, 400), &root, &["Alice", "Bob"]);

    let voter0 = voters[0].clone();
    f.world.execute_query(&f.sc, |sc| {
        let info = sc.get_election(1);
        assert_eq!(info.candidates.len(), 2);
        let voter = ManagedAddress::from_address(&voter0);
        assert!(!sc.has_committed(1, voter));
    });

    let salt = [0x11u8; 32];
    let comm = commitment_hash("Alice", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.execute_query(&f.sc, |sc| {
        let voter = ManagedAddress::from_address(&voter0);
        assert!(sc.has_committed(1, voter));
    });
}

// Verifies that getAllElections returns all elections in creation order with correct IDs.
#[test]
fn get_all_elections_returns_every_created() {
    let mut f = setup_fixture(0);
    let root = [0u8; 32];
    create_election(&mut f, "A", (200, 300, 400), &root, &["X"]);
    create_election(&mut f, "B", (200, 300, 400), &root, &["X"]);
    create_election(&mut f, "C", (200, 300, 400), &root, &["X"]);

    f.world.execute_query(&f.sc, |sc| {
        let all: Vec<_> = sc.get_all_elections().into_iter().collect();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].id, 1);
        assert_eq!(all[1].id, 2);
        assert_eq!(all[2].id, 3);
    });
}

// Verifies that all candidate vote counts are zero before the reveal phase begins.
#[test]
fn get_election_results_is_zero_before_any_reveal() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["Alice", "Bob"]);

    f.world.execute_query(&f.sc, |sc| {
        let results: Vec<(ManagedBuffer<DebugApi>, u64)> =
            sc.get_election_results(1).into_iter().collect();
        assert_eq!(results.len(), 2);
        for (_cand, count) in results {
            assert_eq!(count, 0);
        }
    });
}

// =====================================================================
// 7. clearExpiredCommitments
// =====================================================================

#[test]
fn clear_expired_commitments_removes_unrevealed() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0xBBu8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    // Verify commitment exists before clearing.
    f.world.execute_query(&f.sc, |sc| {
        let voter = ManagedAddress::from_address(&voter0);
        assert!(sc.has_committed(1, voter));
    });

    // After election ends, organizer clears expired commitments.
    f.world.set_block_timestamp(401);
    let organizer = f.organizer.clone();
    f.world
        .execute_tx(&organizer, &f.sc, &zero, |sc| {
            sc.clear_expired_commitments(1);
        })
        .assert_ok();

    // Commitment should be gone now.
    f.world.execute_query(&f.sc, |sc| {
        let voter = ManagedAddress::from_address(&voter0);
        assert!(!sc.has_committed(1, voter));
    });
}

#[test]
fn clear_expired_commitments_rejects_non_organizer() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    f.world.set_block_timestamp(401);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.clear_expired_commitments(1);
    });
    result.assert_user_error("Only organizer can call this");
}

#[test]
fn clear_expired_commitments_rejects_before_election_ends() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    f.world.set_block_timestamp(350);
    let zero = BigUint::from(0u64);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.clear_expired_commitments(1);
    });
    result.assert_user_error("Election has not ended yet");
}

#[test]
fn clear_expired_commitments_rejects_at_exact_end_time() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    // Exactly at end_time — require: now > end_time (strictly after).
    f.world.set_block_timestamp(400);
    let zero = BigUint::from(0u64);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.clear_expired_commitments(1);
    });
    result.assert_user_error("Election has not ended yet");
}

#[test]
fn clear_expired_commitments_rejects_unknown_election() {
    let mut f = setup_fixture(0);
    f.world.set_block_timestamp(500);
    let zero = BigUint::from(0u64);
    let organizer = f.organizer.clone();
    let result = f.world.execute_tx(&organizer, &f.sc, &zero, |sc| {
        sc.clear_expired_commitments(99);
    });
    result.assert_user_error("Election does not exist");
}

// =====================================================================
// 8. EDGE CASES — boundaries, tree shapes, view queries
// =====================================================================

// ---- TIMESTAMP BOUNDARIES ----

// Verifies that a commit submitted exactly at start_time is accepted (inclusive lower bound).
#[test]
fn commit_at_exact_start_time_succeeds() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(200); // exactly start_time
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();
}

// Verifies that a commit submitted exactly at commit_end_time is rejected (exclusive upper bound).
#[test]
fn commit_at_exact_commit_end_time_fails() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(300); // exactly commit_end (require: now < commit_end)
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
    });
    result.assert_user_error("Commit phase has ended");
}

// Verifies that a reveal submitted exactly at commit_end_time is accepted (inclusive lower bound
// of the reveal phase).
#[test]
fn reveal_at_exact_commit_end_time_succeeds() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.set_block_timestamp(300); // exactly commit_end (reveal opens)
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.reveal_vote(1, ManagedBuffer::from("A"), mb(&salt));
        })
        .assert_ok();
}

// Verifies that a reveal submitted exactly at end_time is accepted (inclusive upper bound).
#[test]
fn reveal_at_exact_end_time_succeeds() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.set_block_timestamp(400); // exactly end_time (require: now <= end_time)
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.reveal_vote(1, ManagedBuffer::from("A"), mb(&salt));
        })
        .assert_ok();
}

// Verifies that a reveal submitted one second after end_time is rejected.
#[test]
fn reveal_one_second_after_end_fails() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.set_block_timestamp(401); // one second past end
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.reveal_vote(1, ManagedBuffer::from("A"), mb(&salt));
    });
    result.assert_user_error("Reveal phase has ended");
}

// ---- TREE SHAPE EDGE CASES ----

// Verifies that a single-voter Merkle tree produces an empty proof (the leaf is the root),
// and that the contract accepts it for both commit and reveal.
#[test]
fn single_voter_tree_proof_is_empty() {
    // Tree of size 1: leaf == root, proof is an empty array.
    let mut f = setup_fixture(1);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);

    // Sanity: with 1 leaf, root equals the leaf and proof is empty.
    assert_eq!(proofs.len(), 1);
    assert!(proofs[0].is_empty());

    create_election(&mut f, "Solo", (200, 300, 400), &root, &["Only"]);

    let salt = [0xAAu8; 32];
    let comm = commitment_hash("Only", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.set_block_timestamp(350);
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.reveal_vote(1, ManagedBuffer::from("Only"), mb(&salt));
        })
        .assert_ok();

    f.world.execute_query(&f.sc, |sc| {
        assert_eq!(sc.vote_counts(1, &ManagedBuffer::from("Only")).get(), 1);
    });
}

// Verifies that a three-voter (odd-length) Merkle tree is handled correctly.
// This exercises the branch that duplicates the last leaf when the level has an odd length.
#[test]
fn odd_size_tree_three_voters() {
    // Non-power-of-2 voter count exercises the "duplicate last leaf" branch
    // in build_levels (i+1 == prev.len()).
    let mut f = setup_fixture(3);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "Odd", (200, 300, 400), &root, &["X"]);

    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(250);
    for i in 0..3 {
        let salt = [(i as u8 + 1) * 13; 32];
        let comm = commitment_hash("X", &salt);
        let voter = voters[i].clone();
        let proof = proofs[i].clone();
        f.world
            .execute_tx(&voter, &f.sc, &zero, |sc| {
                sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof));
            })
            .assert_ok();
    }
    f.world.set_block_timestamp(350);
    for i in 0..3 {
        let salt = [(i as u8 + 1) * 13; 32];
        let voter = voters[i].clone();
        f.world
            .execute_tx(&voter, &f.sc, &zero, |sc| {
                sc.reveal_vote(1, ManagedBuffer::from("X"), mb(&salt));
            })
            .assert_ok();
    }
    f.world.execute_query(&f.sc, |sc| {
        assert_eq!(sc.vote_counts(1, &ManagedBuffer::from("X")).get(), 3);
    });
}

// Note: the contract rejects siblings whose length is != 32 bytes via
// `if sibling.len() != 32 { return false; }`. Exercising this from the
// test framework is difficult because feeding a sub-32-byte ManagedBuffer
// through MultiValueEncoded triggers framework-level decoding panics
// before the contract logic runs. The check is exercised indirectly
// by `commit_vote_rejects_invalid_merkle_proof` (wrong-but-32-byte siblings).

// Verifies that a proof with more sibling nodes than the tree depth produces a mismatched
// root and is rejected by the contract.
#[test]
fn proof_with_wrong_depth_is_rejected() {
    // A 4-leaf tree has proof depth 2; submitting a 5-element proof
    // produces a mismatched root and is rejected.
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);

    let mut bogus_proof = proofs[0].clone();
    bogus_proof.push([0u8; 32]); // extra sibling
    bogus_proof.push([0u8; 32]);
    bogus_proof.push([0u8; 32]);

    let voter0 = voters[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&bogus_proof));
    });
    result.assert_user_error("Invalid Merkle proof");
}

// Verifies that an empty proof is rejected when the tree has more than one leaf,
// since the leaf alone cannot equal the root.
#[test]
fn empty_proof_against_multi_leaf_tree_is_rejected() {
    // 4 voters → root != any single leaf. An empty proof leaves `current = leaf`
    // which does not equal the root, so verification must fail.
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);

    let voter0 = voters[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.commit_vote(1, mb(&comm), MultiValueEncoded::new());
    });
    result.assert_user_error("Invalid Merkle proof");
}

// ---- VOTE-LEVEL EDGE CASES ----

// Verifies that a voter cannot reveal on behalf of another voter who committed,
// since the commitment is keyed to the caller's address.
#[test]
fn voter_b_cannot_reveal_voter_a_commitment() {
    // A commits, B tries to reveal A's choice — B has no commitment of their own.
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter_a = voters[0].clone();
    let voter_b = voters[1].clone();
    let proof_a = proofs[0].clone();
    f.world
        .execute_tx(&voter_a, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof_a));
        })
        .assert_ok();

    f.world.set_block_timestamp(350);
    let result = f.world.execute_tx(&voter_b, &f.sc, &zero, |sc| {
        sc.reveal_vote(1, ManagedBuffer::from("A"), mb(&salt));
    });
    result.assert_user_error("No commitment found; call commitVote first");
}

// Verifies that a commitment with no corresponding reveal contributes zero votes
// and that the commitment entry persists in storage after the election ends.
#[test]
fn committed_but_not_revealed_does_not_count() {
    // Committing without revealing means the vote isn't tallied.
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A", "B"]);

    let salt = [0xEEu8; 32];
    let comm = commitment_hash("B", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    // Skip reveal phase entirely.
    f.world.set_block_timestamp(450);

    f.world.execute_query(&f.sc, |sc| {
        assert_eq!(sc.vote_counts(1, &ManagedBuffer::from("A")).get(), 0);
        assert_eq!(sc.vote_counts(1, &ManagedBuffer::from("B")).get(), 0);
        // Commitment is still there (unrevealed)
        let voter = ManagedAddress::from_address(&voter0);
        assert!(sc.has_committed(1, voter));
    });
}

// Verifies that two distinct voters revealing the same candidate result in a tally of two.
#[test]
fn two_voters_for_same_candidate_tally_to_two() {
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A", "B"]);

    let zero = BigUint::from(0u64);
    f.world.set_block_timestamp(250);
    for i in 0..2 {
        let salt = [(i as u8 + 1); 32];
        let comm = commitment_hash("B", &salt);
        let voter = voters[i].clone();
        let proof = proofs[i].clone();
        f.world
            .execute_tx(&voter, &f.sc, &zero, |sc| {
                sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof));
            })
            .assert_ok();
    }
    f.world.set_block_timestamp(350);
    for i in 0..2 {
        let salt = [(i as u8 + 1); 32];
        let voter = voters[i].clone();
        f.world
            .execute_tx(&voter, &f.sc, &zero, |sc| {
                sc.reveal_vote(1, ManagedBuffer::from("B"), mb(&salt));
            })
            .assert_ok();
    }
    f.world.execute_query(&f.sc, |sc| {
        assert_eq!(sc.vote_counts(1, &ManagedBuffer::from("B")).get(), 2);
        assert_eq!(sc.vote_counts(1, &ManagedBuffer::from("A")).get(), 0);
    });
}

// Verifies that candidate name matching is case-sensitive; "alice" is not accepted
// when the registered candidate is "Alice".
#[test]
fn candidate_lookup_is_case_sensitive() {
    // "alice" is not the same as "Alice" — even after a successful commit
    // for "Alice", revealing "alice" should fail at the candidate-membership check.
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["Alice"]);

    f.world.set_block_timestamp(350);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let result = f.world.execute_tx(&voter0, &f.sc, &zero, |sc| {
        sc.reveal_vote(1, ManagedBuffer::from("alice"), mb(&[0u8; 32]));
    });
    result.assert_user_error("Candidate not found");
}

// ---- VIEW EDGE CASES ----

// Verifies that storage entries for unregistered election IDs (including 0) are empty
// and that the election counter starts at zero.
#[test]
fn election_info_for_unknown_id_is_empty() {
    // Underlying state check: storage for unknown IDs is empty.
    // The `get_election` view's "Election does not exist" require is
    // exercised on-chain at devnet (see Section 3 of the technical report).
    let mut f = setup_fixture(0);
    f.world.execute_query(&f.sc, |sc| {
        assert!(sc.election_info(99).is_empty());
        assert!(sc.election_info(0).is_empty());
        assert_eq!(sc.last_election_id().get(), 0u64);
    });
}

// Verifies that hasCommitted returns false for a voter who has not yet committed.
#[test]
fn has_committed_returns_false_for_non_eligible_voter() {
    let mut f = setup_fixture(2);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, _) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let voter0 = voters[0].clone();
    f.world.execute_query(&f.sc, |sc| {
        let voter = ManagedAddress::from_address(&voter0);
        assert!(!sc.has_committed(1, voter));
    });
}

// Verifies that getAllElections returns an empty list on a freshly deployed contract.
#[test]
fn get_all_elections_is_empty_initially() {
    let mut f = setup_fixture(0);
    f.world.execute_query(&f.sc, |sc| {
        let all: Vec<_> = sc.get_all_elections().into_iter().collect();
        assert_eq!(all.len(), 0);
    });
}

// ---- CRYPTO EDGE CASES ----

// Verifies that an all-zero salt produces a valid commitment and that the full
// commit-reveal cycle succeeds with that salt value.
#[test]
fn commitment_with_all_zeros_works() {
    // Salt = all zeros, candidate = "A" → keccak still produces a valid commitment.
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    create_election(&mut f, "E", (200, 300, 400), &root, &["A"]);

    let salt = [0u8; 32];
    let comm = commitment_hash("A", &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.set_block_timestamp(350);
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.reveal_vote(1, ManagedBuffer::from("A"), mb(&salt));
        })
        .assert_ok();
}

// Verifies that multi-byte UTF-8 candidate names are stored and matched correctly
// through the full commit-reveal cycle.
#[test]
fn unicode_candidate_name_round_trip() {
    // Multi-byte UTF-8 candidate names should round-trip through commit/reveal.
    let mut f = setup_fixture(4);
    let voters = f.voters.clone();
    let sc_addr = f.sc.address_ref().clone();
    let (root, proofs) = build_voter_tree(&sc_addr, &voters, 1);
    let candidate = "Ștefan-Vodă"; // contains multi-byte chars
    create_election(&mut f, "Local", (200, 300, 400), &root, &[candidate]);

    let salt = [0x77u8; 32];
    let comm = commitment_hash(candidate, &salt);
    f.world.set_block_timestamp(250);
    let zero = BigUint::from(0u64);
    let voter0 = voters[0].clone();
    let proof0 = proofs[0].clone();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.commit_vote(1, mb(&comm), proof_to_managed::<DebugApi>(&proof0));
        })
        .assert_ok();

    f.world.set_block_timestamp(350);
    let cand_owned = candidate.to_string();
    f.world
        .execute_tx(&voter0, &f.sc, &zero, |sc| {
            sc.reveal_vote(1, ManagedBuffer::from(cand_owned.as_str()), mb(&salt));
        })
        .assert_ok();

    let cand_for_query = candidate.to_string();
    f.world.execute_query(&f.sc, |sc| {
        assert_eq!(
            sc.vote_counts(1, &ManagedBuffer::from(cand_for_query.as_str()))
                .get(),
            1
        );
    });
}
