# Air interface encryption, TEA set B

Status as of v0.8.1. `crates/tetra-entities/src/aie/mod.rs` (`ksg_available`) points here.
This is the constraint, not a design for turning the algorithms on.

TEA5, TEA6 and TEA7 (ETSI TS 104 053-2, 192-bit keys, Rijndael-256) are implemented in
`crates/tetra-security` and registered as KSG numbers 4–6. The cell does not offer them.
`ksg_available` accepts only set A (TEA1–TEA4).

Set B on the air needs, and this tree does not have:

- a 192-bit SCKX in the configuration and the key store
- the 80-bit initialisation vector (carrier, location area, colour code, PDU counter)
- the 34-bit key-stream reservation with MAC address encryption
- K2 authentication

Normative reference for that air interface: ETSI TS 100 392-7 V4.1.1. The Security page
lists TEA5–TEA7 as unavailable. Class 2 and class 3 today run TEA1–TEA4; see
[aie-class2-plan.md](aie-class2-plan.md) and [sc3-implementation.md](sc3-implementation.md).
