# Veyll Language Formal Specification (v1.0.0)

> **Status:** Frozen — Veyll 1.0.0 General Availability  
> **Tagline:** *Beyond linear execution.*

This document defines the formal syntax, static type system, temporal operational semantics, and deterministic cryptographic replay guarantees of **Veyll** (`.vyl`).

---

## 1. Lexical Structure & Concrete Grammar (EBNF)

```ebnf
Module        ::= Directive* Item*
Directive     ::= "#!" "[" "no_prelude" "]"
Item          ::= Visibility? ( UseDecl | ConstDecl | StateDecl | ConstraintDecl
                              | BranchDecl | StructDecl | EnumDecl | TraitDecl
                              | ImplDecl | FnDecl | TestDecl )
Visibility    ::= "pub"
UseDecl       ::= "use" Path ( "::" "{" Ident ("," Ident)* ","? "}" )?
ConstDecl     ::= "const" Ident ":" Type "=" Expr ";"?
StateDecl     ::= "state" Ident "(" Ident ")" ":" Type "=" Expr ";"?
ConstraintDecl::= ("constraint" | "invariant") Ident "{" Expr "}"
BranchDecl    ::= "branch" Ident "(" ParamList? ")" "{" BranchArm* "}"
BranchArm     ::= Ident "~>" Transition ("," Transition)*
Transition    ::= Ident "(" TempIndex ")" "=" Expr
StructDecl    ::= "struct" Ident GenericParams? "{" FieldList? "}"
EnumDecl      ::= "enum" Ident GenericParams? "{" VariantList? "}"
TraitDecl     ::= "trait" Ident GenericParams? "{" FnSig* "}"
ImplDecl      ::= "impl" GenericParams? Ident ("for" Type)? "{" FnDecl* "}"
FnDecl        ::= ("@" "intrinsic" "(" StringLit ")")? FnSig Contract* Block?
Contract      ::= "requires" Expr | "ensures" Expr | "modifies" Ident ("," Ident)*
TestDecl      ::= "test" Ident Block

TempIndex     ::= "t" | "t" "+" IntLit | "t" "-" IntLit | IntLit
Type          ::= Ident GenericArgs? | "(" Type ("," Type)* ")"
Expr          ::= Quantifier | MatchExpr | IfExpr | Closure | BinaryExpr
Quantifier    ::= ("forall" | "exists") Ident ("in" Expr ".." Expr)? ":" Expr
MatchExpr     ::= "match" Expr "{" (Pattern "=>" (Block | Expr) ","?)* "}"
```

---

## 2. Static Type System ($\Gamma \vdash e : \tau$)

1. **Temporal State Typing:** Every declaration `state X(t) : τ = e₀` introduces a temporally-indexed symbol $X : \mathbb{Z}_{\ge 0} \to \tau$ with initial condition $\Gamma \vdash e_0 : \tau$.
2. **Temporal Index Discipline:** Inside a `constraint` or `branch` body, temporal access `X(ι)` requires $\iota \in \{t, t+k, t-k, k\}$ where $k \in \mathbb{Z}_{\ge 0}$. Transitions `X(t + 1) = e` require $\Gamma, t : \text{Tick} \vdash e : \tau$.
3. **Generics & Trait Bounds:** A generic call `f<τ₁, ...>(args)` succeeds iff every trait bound $B$ on type parameter $T_i$ has a verified `impl B for τᵢ`.
4. **Function Contracts:** For `fn f(p̄) : τ requires P ensures Q modifies M`, $\Gamma, \bar{p} \vdash P : \text{Bool}$ and $\Gamma, \bar{p}, \text{result} : \tau \vdash Q : \text{Bool}$.

---

## 3. Small-Step Operational Semantics & Reversibility

Let a **World State** $\sigma : \text{StateId} \to \text{Val}$ map each declared state variable to an immutable value. A **Timeline** $\Theta = (\text{id}, [\sigma_0, \sigma_1, \dots, \sigma_T], \text{status})$ records the immutable history of states indexed by logical tick $t \in [0, T]$.

### 3.1 Branch Forking & Deterministic Transition
Given a branch `b(args)` with arms $a_1, \dots, a_k$ (ordered canonically):
$$\frac{\sigma_{t+1}^{(i)} = \text{eval\_arm}(a_i, \sigma_t, \text{args})}{\langle \Theta_t, b(\text{args}) \rangle \longrightarrow \{\Theta_{t+1}^{(1)}, \dots, \Theta_{t+1}^{(k)}\}}$$

### 3.2 Constraint Evaluation & Deterministic Pruning
For every invariant $C \in \mathcal{C}$ at tick $t$:
- If $\text{eval}(C, \Theta, t) = \text{true}$ for all $C \in \mathcal{C}$, $\Theta$ remains **Active / Verified (`●`)**.
- If $\exists C \in \mathcal{C}$ such that $\text{eval}(C, \Theta, t) = \text{false}$, $\Theta$ is deterministically **Pruned (`✕`)** at exact tick $t$ with diagnostic witness `(id, t, C)`.

### 3.3 Zero-Cost Reversibility ($t \to t - 1$)
Because $\Theta$ stores immutable snapshots $[\sigma_0, \dots, \sigma_T]$ and every transition `~>` is a pure function of $(\sigma_t, \text{args})$, stepping backward from $t$ to $t - 1$ is a pure $O(1)$ index projection:
$$\text{step\_back}(\Theta, t) = \Theta[t - 1] \quad (t > 0), \qquad \text{step\_back}(\text{step\_forward}(\Theta, a), t + 1) = \Theta[t]$$

---

## 4. Cryptographic Replay Determinism & `.vyltrace`

1. **Canonical Ordering:** All solver maps, timeline IDs, and branch forks use deterministic lexicographical / `BTreeMap` ordering — zero randomized hash seeds.
2. **Canonical Float Normalization:** IEEE-754 `Float` values normalize `-0.0` to `+0.0` and all NaN payloads to a single canonical bit pattern `0x7ff8_0000_0000_0000` prior to hashing.
3. **State & Merkle Hashing:** Each tick $t$ produces a domain-separated BLAKE3 digest $H_t = \text{BLAKE3}(\text{0x02} \parallel t \parallel \text{canonical}(\sigma_t) \parallel H_{t-1})$. Running any `.vyl` program twice produces identical branch IDs, identical pruning ticks, and identical BLAKE3 state hashes across all Tier-1 platforms.
