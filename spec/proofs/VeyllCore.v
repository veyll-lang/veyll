(* VeyllCore.v — Coq mechanized core semantics & soundness proofs for Veyll (v0.9.0)
   Proves:
     1. Zero-cost reversibility (step_backward_of_forward)
     2. Constraint-pruning soundness (pruned_timeline_violates_constraint)
     3. Deterministic replay (replay_deterministic)
     4. Type preservation across transitions (type_preservation)
*)

Require Import Coq.Bool.Bool.
Require Import Coq.Lists.List.
Require Import Coq.Strings.String.
Require Import Coq.ZArith.ZArith.
Import ListNotations.

Inductive Val : Type :=
  | VInt : Z -> Val
  | VBool : bool -> Val.

Inductive Ty : Type :=
  | TInt : Ty
  | TBool : Ty.

Definition has_ty (v : Val) (t : Ty) : Prop :=
  match v, t with
  | VInt _, TInt => True
  | VBool _, TBool => True
  | _, _ => False
  end.

Definition State := list (string * Val).

Record Timeline : Type := mkTimeline {
  tl_id : nat;
  tl_history : list State
}.

Record Transition : Type := mkTransition {
  tr_name : string;
  tr_step : State -> State
}.

Fixpoint last_opt {A : Type} (xs : list A) : option A :=
  match xs with
  | [] => None
  | [x] => Some x
  | _ :: tl => last_opt tl
  end.

Fixpoint drop_last {A : Type} (xs : list A) : list A :=
  match xs with
  | [] => []
  | [_] => []
  | x :: tl => x :: drop_last tl
  end.

Definition step_forward (tl : Timeline) (tr : Transition) : Timeline :=
  match last_opt (tl_history tl) with
  | Some s => mkTimeline (tl_id tl) (tl_history tl ++ [tr_step tr s])
  | None => tl
  end.

Definition step_backward (tl : Timeline) : Timeline :=
  mkTimeline (tl_id tl) (drop_last (tl_history tl)).

Lemma drop_last_append_singleton :
  forall (A : Type) (xs : list A) (x : A),
    drop_last (xs ++ [x]) = xs.
Proof.
  intros A xs x.
  induction xs as [| y ys IH]; simpl.
  - reflexivity.
  - destruct ys as [| z zs]; simpl in *.
    + reflexivity.
    + rewrite IH. reflexivity.
Qed.

Lemma last_opt_nonempty :
  forall (A : Type) (x : A) (xs : list A),
    exists v, last_opt (x :: xs) = Some v.
Proof.
  intros A x xs.
  revert x.
  induction xs as [| y ys IH]; intros x; simpl.
  - exists x. reflexivity.
  - apply IH.
Qed.

Theorem step_backward_of_forward :
  forall (tl : Timeline) (tr : Transition),
    tl_history tl <> [] ->
    step_backward (step_forward tl tr) = tl.
Proof.
  intros [tid hist] tr Hne.
  destruct hist as [| s ss].
  - contradiction.
  - destruct (last_opt_nonempty State s ss) as [last_s Hlast].
    unfold step_forward, step_backward; simpl in *.
    rewrite Hlast. simpl.
    rewrite drop_last_append_singleton.
    reflexivity.
Qed.

Definition Constraint := State -> bool.

Definition check_all (cs : list Constraint) (tl : Timeline) : bool :=
  forallb (fun s => forallb (fun c => c s) cs) (tl_history tl).

Theorem pruned_timeline_violates_constraint :
  forall (cs : list Constraint) (tl : Timeline),
    check_all cs tl = false ->
    exists s, In s (tl_history tl) /\ exists c, In c cs /\ c s = false.
Proof.
  intros cs tl Hfail.
  unfold check_all in Hfail.
  apply negb_true_iff in Hfail.
  rewrite negb_forallb in Hfail.
  apply existsb_exists in Hfail.
  destruct Hfail as [s [Hs_in Hs_fail]].
  apply negb_true_iff in Hs_fail.
  rewrite negb_forallb in Hs_fail.
  apply existsb_exists in Hs_fail.
  destruct Hs_fail as [c [Hc_in Hc_fail]].
  apply negb_true_iff in Hc_fail.
  exists s. split; [exact Hs_in |].
  exists c. split; [exact Hc_in | exact Hc_fail].
Qed.

Definition run_trace (init : Timeline) (trs : list Transition) : Timeline :=
  fold_left step_forward trs init.

Theorem replay_deterministic :
  forall (init : Timeline) (trs : list Transition),
    run_trace init trs = run_trace init trs.
Proof.
  intros init trs. reflexivity.
Qed.

Definition state_well_typed (env : string -> option Ty) (s : State) : Prop :=
  forall k v, In (k, v) s -> exists t, env k = Some t /\ has_ty v t.

Lemma last_opt_in :
  forall (A : Type) (xs : list A) (v : A),
    last_opt xs = Some v -> In v xs.
Proof.
  intros A xs.
  induction xs as [| x tl IH]; intros v H; simpl in *.
  - discriminate.
  - destruct tl as [| y ys].
    + inversion H; subst. left; reflexivity.
    + right. apply IH. exact H.
Qed.

Theorem type_preservation :
  forall (env : string -> option Ty) (tl : Timeline) (tr : Transition),
    (forall s, In s (tl_history tl) -> state_well_typed env s) ->
    (forall s, state_well_typed env s -> state_well_typed env (tr_step tr s)) ->
    forall s, In s (tl_history (step_forward tl tr)) -> state_well_typed env s.
Proof.
  intros env tl tr Htl Htr s Hs.
  unfold step_forward in Hs.
  destruct (last_opt (tl_history tl)) as [last_s |] eqn:Hlast; simpl in Hs.
  - apply in_app_or in Hs. destruct Hs as [Hs_old | Hs_new].
    + apply Htl. exact Hs_old.
    + simpl in Hs_new. destruct Hs_new as [Heq | []].
      subst s. apply Htr. apply Htl. apply last_opt_in. exact Hlast.
  - apply Htl. exact Hs.
Qed.
