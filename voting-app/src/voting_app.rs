#![no_std]

#[allow(unused_imports)]
use multiversx_sc::derive_imports::*;
use multiversx_sc::imports::*;

const HASH_LEN: usize = 32;

// Holds all metadata for a single election, including the candidate list, the three-phase
// time window, and the Merkle root used to verify voter eligibility.
#[type_abi]
#[derive(TopEncode, TopDecode, NestedEncode, NestedDecode, ManagedVecItem)]
pub struct ElectionInfo<M: ManagedTypeApi> {
    pub id: u64,
    pub name: ManagedBuffer<M>,
    pub start_time: u64,
    pub commit_end_time: u64, // deadline for submitting vote commitments
    pub end_time: u64,        // deadline for revealing committed votes
    pub candidates: ManagedVec<M, ManagedBuffer<M>>,
    pub merkle_root: ManagedBuffer<M>, // 32-byte root of the eligible-voter Merkle tree
}

#[multiversx_sc::contract]
pub trait VotingApp {
    // Initializes the contract and sets the deployer as the organizer.
    #[init]
    fn init(&self) {
        let caller = self.blockchain().get_caller();
        self.organizer().set(caller);
    }

    #[upgrade]
    fn upgrade(&self) {}

    // Creates a new election with the given name, time window, candidate list, and eligible-voter
    // Merkle root. Restricted to the organizer. Returns the newly assigned election ID.
    #[endpoint(createElection)]
    #[allow_multiple_var_args]
    fn create_election(
        &self,
        name: ManagedBuffer,
        start_time: u64,
        commit_end_time: u64,
        end_time: u64,
        merkle_root: ManagedBuffer,
        candidates: MultiValueEncoded<ManagedBuffer>,
    ) -> u64 {
        self.require_organizer();
        require!(!name.is_empty(), "Election name cannot be empty");
        require!(start_time < commit_end_time, "Start must be before commit deadline");
        require!(commit_end_time < end_time, "Commit deadline must be before reveal deadline");
        require!(candidates.len() > 0, "Election must have at least one candidate");
        require!(merkle_root.len() == HASH_LEN, "Merkle root must be 32 bytes");

        let now = self.blockchain().get_block_timestamp_seconds().as_u64_seconds();
        require!(start_time >= now, "Start time cannot be in the past");

        // Increment the global counter and assign the next election ID.
        let id = self.last_election_id().get() + 1;
        self.last_election_id().set(id);

        // Validate and collect candidate names into a managed vector.
        let mut vec = ManagedVec::new();
        for c in candidates {
            require!(!c.is_empty(), "Candidate name cannot be empty");
            vec.push(c);
        }

        self.election_info(id).set(ElectionInfo {
            id,
            name,
            start_time,
            commit_end_time,
            end_time,
            candidates: vec,
            merkle_root,
        });
        id
    }

    // Commit phase: the voter submits a hidden commitment (keccak256 of candidate and salt)
    // together with a Merkle proof confirming eligibility. The actual vote remains concealed on-chain.
    #[endpoint(commitVote)]
    fn commit_vote(
        &self,
        election_id: u64,
        commitment: ManagedBuffer,
        merkle_proof: MultiValueEncoded<ManagedBuffer>,
    ) {
        let caller = self.blockchain().get_caller();
        let info_mapper = self.election_info(election_id);
        require!(!info_mapper.is_empty(), "Election does not exist");

        let info = info_mapper.get();
        let now = self.blockchain().get_block_timestamp_seconds().as_u64_seconds();

        require!(now >= info.start_time, "Commit phase not started");
        require!(now < info.commit_end_time, "Commit phase has ended");
        require!(commitment.len() == HASH_LEN, "Commitment must be 32 bytes");
        // Prevent duplicate commitments from the same voter.
        require!(
            !self.commitment_store(election_id).contains_key(&caller),
            "Already committed"
        );

        // Derive the voter's Merkle leaf and verify the proof against the stored root.
        let leaf = self.compute_merkle_leaf(election_id, &caller);
        require!(
            self.verify_merkle_proof(&leaf, &info.merkle_root, &merkle_proof),
            "Invalid Merkle proof"
        );

        // Persist the commitment for verification during the reveal phase.
        self.commitment_store(election_id).insert(caller, commitment);
    }

    // Reveal phase: the voter discloses their candidate and salt. The contract recomputes
    // keccak256(candidate || salt) and validates it against the stored commitment.
    // On success, the vote is tallied and the commitment entry is removed.
    #[endpoint(revealVote)]
    fn reveal_vote(
        &self,
        election_id: u64,
        candidate: ManagedBuffer,
        salt: ManagedBuffer,
    ) {
        let caller = self.blockchain().get_caller();
        let info_mapper = self.election_info(election_id);
        require!(!info_mapper.is_empty(), "Election does not exist");

        let info = info_mapper.get();
        let now = self.blockchain().get_block_timestamp_seconds().as_u64_seconds();

        require!(now >= info.commit_end_time, "Reveal phase not started yet");
        require!(now <= info.end_time, "Reveal phase has ended");
        require!(salt.len() == HASH_LEN, "Salt must be 32 bytes");
        require!(
            info.candidates.iter().any(|c| c.clone_value() == candidate),
            "Candidate not found"
        );

        // Ensure the voter submitted a commitment during the commit phase.
        let stored = match self.commitment_store(election_id).get(&caller) {
            Some(v) => v,
            None => sc_panic!("No commitment found; call commitVote first"),
        };

        // Recompute the commitment hash and compare it against the stored value.
        let mut hash_input = ManagedBuffer::new();
        hash_input.append(&candidate);
        hash_input.append(&salt);
        let computed = self.crypto().keccak256(hash_input);
        let computed_buf = ManagedBuffer::new_from_bytes(&computed.to_byte_array());

        require!(&computed_buf == &stored, "Commitment mismatch: wrong candidate or salt");

        // Commitment verified — remove it and increment the candidate's vote tally.
        self.commitment_store(election_id).remove(&caller);
        let cnt = self.vote_counts(election_id, &candidate).get();
        self.vote_counts(election_id, &candidate).set(cnt + 1);
    }

    // Returns the full info struct for all elections.
    #[view(getAllElections)]
    fn get_all_elections(&self) -> MultiValueEncoded<ElectionInfo<Self::Api>> {
        let mut result = MultiValueEncoded::new();
        let last_id = self.last_election_id().get();
        for id in 1..=last_id {
            result.push(self.election_info(id).get());
        }
        result
    }

    // Returns the full info struct for a single election, identified by ID.
    #[view(getElection)]
    fn get_election(&self, election_id: u64) -> ElectionInfo<Self::Api> {
        let mapper = self.election_info(election_id);
        require!(!mapper.is_empty(), "Election does not exist");
        mapper.get()
    }

    // Returns the list of candidate names for a given election.
    #[view(getElectionCandidates)]
    fn get_election_candidates(&self, election_id: u64) -> MultiValueEncoded<ManagedBuffer> {
        let mapper = self.election_info(election_id);
        require!(!mapper.is_empty(), "Election does not exist");
        let info = mapper.get();
        let mut result = MultiValueEncoded::new();
        for c in info.candidates.iter() {
            result.push(c.clone_value());
        }
        result
    }

    // Returns each candidate paired with their current vote count.
    // Results are queryable at any time but are only final after the reveal phase ends.
    #[view(getElectionResults)]
    fn get_election_results(&self, election_id: u64) -> MultiValueEncoded<(ManagedBuffer, u64)> {
        let mapper = self.election_info(election_id);
        require!(!mapper.is_empty(), "Election does not exist");
        let info = mapper.get();
        let mut result = MultiValueEncoded::new();
        for c in info.candidates.iter() {
            let cv = c.clone_value();
            let cnt = self.vote_counts(election_id, &cv).get();
            result.push((cv, cnt));
        }
        result
    }

    // Returns whether the given address has already submitted a commitment for this election.
    #[view(hasCommitted)]
    fn has_committed(&self, election_id: u64, voter: ManagedAddress) -> bool {
        self.commitment_store(election_id).contains_key(&voter)
    }

    // Removes all unrevealed commitments for a completed election, freeing on-chain storage.
    // Restricted to the organizer and can only be called after the election has ended.
    #[endpoint(clearExpiredCommitments)]
    fn clear_expired_commitments(&self, election_id: u64) {
        self.require_organizer();
        let mapper = self.election_info(election_id);
        require!(!mapper.is_empty(), "Election does not exist");
        let info = mapper.get();
        let now = self.blockchain().get_block_timestamp_seconds().as_u64_seconds();
        require!(now > info.end_time, "Election has not ended yet");
        self.commitment_store(election_id).clear();
    }

    // Returns whether the caller is the organizer of this contract.
    #[view(isOrganizer)]
    fn is_organizer(&self) -> bool {
        self.blockchain().get_caller() == self.organizer().get()
    }

    // Computes the voter's unique Merkle leaf as keccak256(voter_address || sc_address || election_id).
    // Incorporating the contract address scopes the leaf to this specific deployment.
    fn compute_merkle_leaf(&self, election_id: u64, caller: &ManagedAddress) -> ManagedBuffer {
        let mut payload = ManagedBuffer::new();
        payload.append(caller.as_managed_buffer());
        payload.append(self.blockchain().get_sc_address().as_managed_buffer());
        payload.append(&ManagedBuffer::new_from_bytes(&election_id.to_be_bytes()));
        let hash = self.crypto().keccak256(payload);
        ManagedBuffer::new_from_bytes(&hash.to_byte_array())
    }

    // Traverses the Merkle tree using the provided sibling hashes. At each level, the two
    // nodes are lexicographically sorted before hashing, making the proof position-independent.
    // Returns true if the recomputed root matches the stored Merkle root.
    fn verify_merkle_proof(
        &self,
        leaf: &ManagedBuffer,
        merkle_root: &ManagedBuffer,
        proof: &MultiValueEncoded<ManagedBuffer>,
    ) -> bool {
        let mut current = leaf.clone();
        for sibling in proof.clone() {
            if sibling.len() != HASH_LEN {
                return false;
            }
            let cur_bytes = current.to_boxed_bytes();
            let sib_bytes = sibling.to_boxed_bytes();
            // Lexicographically sort the pair before hashing to ensure a consistent order.
            let mut combined = ManagedBuffer::new();
            if cur_bytes.as_slice() <= sib_bytes.as_slice() {
                combined.append(&current);
                combined.append(&sibling);
            } else {
                combined.append(&sibling);
                combined.append(&current);
            }
            let hash = self.crypto().keccak256(combined);
            current = ManagedBuffer::new_from_bytes(&hash.to_byte_array());
        }
        &current == merkle_root
    }

    // Reverts the transaction if the caller is not the organizer.
    fn require_organizer(&self) {
        require!(
            self.blockchain().get_caller() == self.organizer().get(),
            "Only organizer can call this"
        );
    }


    #[storage_mapper("organizer")]
    fn organizer(&self) -> SingleValueMapper<ManagedAddress>;

    #[storage_mapper("lastElectionId")]
    fn last_election_id(&self) -> SingleValueMapper<u64>;

    #[storage_mapper("electionInfo")]
    fn election_info(&self, id: u64) -> SingleValueMapper<ElectionInfo<Self::Api>>;

    #[storage_mapper("voteCounts")]
    fn vote_counts(&self, id: u64, candidate: &ManagedBuffer) -> SingleValueMapper<u64>;

    #[storage_mapper("commitmentStore")]
    fn commitment_store(&self, election_id: u64) -> MapMapper<ManagedAddress, ManagedBuffer>;
}
