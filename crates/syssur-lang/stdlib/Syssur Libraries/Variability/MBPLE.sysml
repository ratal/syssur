library package Variability {
	doc
	/*
	 * Native Syssur Model-Based Product Line Engineering (MBPLE) library
	 * complementing SysML v2 `variation` / `variant` and `assert constraint`.
	 */

	library package MBPLE {
		doc
		/*
		 * Cross-variation constraint metadata (`@Requires`, `@Excludes`, `@VariantGroup`)
		 * for interdisciplinary SysML v2 configuration matrices and Z3 solving.
		 */

		private import ScalarValues::*;

		metadata def Requires {
			doc /* Declares that selecting `whenVariant` on `whenPoint` requires `requireVariant` on `requirePoint`. */
			attribute whenPoint : String;
			attribute whenVariant : String;
			attribute requirePoint : String;
			attribute requireVariant : String;
			attribute rationale : String [0..1];
		}

		metadata def Excludes {
			doc /* Declares that `variantA` on `pointA` and `variantB` on `pointB` are mutually incompatible. */
			attribute pointA : String;
			attribute variantA : String;
			attribute pointB : String;
			attribute variantB : String;
			attribute rationale : String [0..1];
		}

		metadata def VariantGroup {
			doc /* Annotates a variation point with discipline classification and cardinality bounds. */
			attribute discipline : String [0..1];
			attribute minSelect : Integer [0..1];
			attribute maxSelect : Integer [0..1];
			attribute rationale : String [0..1];
		}
	}
}
