import Fock
import Fixed
import Equality
import Dimensions
import Ordering

/-! Public statements and logical dependencies for the independent replay. -/
open Rhizo.TwoRows

#check Rhizo.TwoRows.minimum
#check Rhizo.TwoRows.minimizer_iff
#check Rhizo.TwoRows.pair_dimension
#check Rhizo.TwoRows.ordering
#check Rhizo.TwoRows.violation
#check Rhizo.TwoRows.fixed_violation_hi
#check Rhizo.TwoRows.Fock.ordering

#print axioms Rhizo.TwoRows.partner_test
#print axioms Rhizo.TwoRows.via_partner
#print axioms Rhizo.TwoRows.trace_identity
#print axioms Rhizo.TwoRows.gap_identity
#print axioms Rhizo.TwoRows.hermitian_floor
#print axioms Rhizo.TwoRows.candidate_physical
#print axioms Rhizo.TwoRows.density_attained
#print axioms Rhizo.TwoRows.minimum
#print axioms Rhizo.TwoRows.minimizer_iff
#print axioms Rhizo.TwoRows.pair_eq_iff_mem
#print axioms Rhizo.TwoRows.pair_dimension
#print axioms Rhizo.TwoRows.threshold
#print axioms Rhizo.TwoRows.ordering
#print axioms Rhizo.TwoRows.violation
#print axioms Rhizo.TwoRows.fixed_violation
#print axioms Rhizo.TwoRows.fixed_violation_hi
#print axioms Rhizo.TwoRows.Fock.sorted
#print axioms Rhizo.TwoRows.Fock.no_duplicates
#print axioms Rhizo.TwoRows.Fock.coverage
#print axioms Rhizo.TwoRows.Fock.census
#print axioms Rhizo.TwoRows.Fock.ordering
