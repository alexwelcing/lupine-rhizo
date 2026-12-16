import Lupine.halide_barrier_readout_fp64.sm90_37b0d88708.Goal
import Lupine.halide_barrier_readout_buggy_fp32.sm90_1af284f92a.BugDisproof
import Reconstruct.StmtElab

/-!
The L4 instruction trees can be compared to the published sm_90 trees.
TensorLean at this commit explicitly rejects sm_75. Check this negative case
without changing the target or the parser. Neither result certifies hardware,
compiler, JIT, ABI, source data or model performance.
-/
open PtxSem.Semantics
namespace Lupine.HalideTargets
open Lupine.halide_barrier_readout_fp64.sm90_37b0d88708
open Lupine.halide_barrier_readout_buggy_fp32.sm90_1af284f92a

def t4Support : String := include_str "../receipts/nvcc-75/halide_barrier_readout_fp64.sm75.ptx"
def l4Support : String := include_str "../receipts/nvcc-89/halide_barrier_readout_fp64.sm89.ptx"
def t4Control : String := include_str "../receipts/nvcc-75/halide_barrier_readout_buggy_fp32.sm75.ptx"
def l4Control : String := include_str "../receipts/nvcc-89/halide_barrier_readout_buggy_fp32.sm89.ptx"
/-- error: stmt_of% halide_barrier_readout_fp64: unsupported target sm_75 -/
#guard_msgs in
example : Stmt := stmt_of% t4Support "halide_barrier_readout_fp64"
/-- error: stmt_of% halide_barrier_readout_buggy_fp32: unsupported target sm_75 -/
#guard_msgs in
example : Stmt := stmt_of% t4Control "halide_barrier_readout_buggy_fp32"

def l4 : Stmt := stmt_of% l4Support "halide_barrier_readout_fp64"
def l4f : Stmt := stmt_of% l4Control "halide_barrier_readout_buggy_fp32"
theorem l4_body : l4 = Functional.body := by rfl
theorem l4_control : l4f = BugDisproof.body := by rfl
theorem transfer (P : Stmt → Prop) (h : P Functional.body) : P l4 := by
  rw [l4_body]
  exact h

#print axioms l4_body
#print axioms l4_control
#print axioms transfer
#print axioms Functional.sgrid_frame_and_footprint
#print axioms Functional.all_structural
#print axioms Functional.final_values
#print axioms Tolerance.write_fits
#print axioms Termination.dlf_all_ctas
#print axioms DataRaceFree.drf_holds
#print axioms BugDisproof.bug_pre_holds
#print axioms BugDisproof.bug_ptxValue_exact_and_hw
#print axioms BugDisproof.not_lowered_post_fp32
end Lupine.HalideTargets
