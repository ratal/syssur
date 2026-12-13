library package AutomotiveSafety {
	doc
	/*
	 * Native Syssur functional safety libraries for automotive systems.
	 */

	library package ISO26262 {
		doc
		/*
		 * ISO 26262 Functional Safety library for SysML v2.
		 *
		 * Covers Part 3 (Item definition, MalfunctioningBehavior, OperationalSituation,
		 * Hazard, HazardousEvent, HARA, S/E/C -> ASIL QM/A/B/C/D calculation, SafetyGoal
		 * with FTTI & SafeState) as well as Part 4 & Part 9 extensions (Functional & Technical
		 * Safety Requirements and ASIL decomposition).
		 */

		private import ScalarValues::*;
		private import ISQ::DurationValue;
		public import CausationConnections::*;
		private import Metaobjects::SemanticMetadata;

		enum def ASIL {
			doc /* Automotive Safety Integrity Level (ISO 26262-1 / 26262-3). */
			QM;
			ASIL_A;
			ASIL_B;
			ASIL_C;
			ASIL_D;
		}

		enum def Severity {
			doc /* Severity classification S0..S3 (ISO 26262-3 Table 1). */
			S0;
			S1;
			S2;
			S3;
		}

		enum def Exposure {
			doc /* Probability of exposure E0..E4 (ISO 26262-3 Table 2). */
			E0;
			E1;
			E2;
			E3;
			E4;
		}

		enum def Controllability {
			doc /* Controllability classification C0..C3 (ISO 26262-3 Table 3). */
			C0;
			C1;
			C2;
			C3;
		}

		enum def FailureModeCategory {
			doc /* Generic guideword categories for hazard identification / HAZOP. */
			LossOfFunction;
			UnintendedActivation;
			ErroneousOutput;
			DelayedResponse;
			PartialDegradation;
		}

		enum def FaultGateKind {
			doc /* Boolean logic gate kind for Fault Tree Analysis (IEC 61025). */
			AND;
			OR;
		}

		enum def ActionPriority {
			doc /* AIAG-VDA FMEA Action Priority level. */
			Low;
			Medium;
			High;
		}

		calc def DetermineASIL {
			doc /* Computes the normative ASIL from Severity, Exposure, and Controllability (ISO 26262-3 Table 4). */
			in s : Severity;
			in e : Exposure;
			in c : Controllability;

			private attribute sRank : Integer =
				if s == Severity::S3 ? 3
				else if s == Severity::S2 ? 2
				else if s == Severity::S1 ? 1
				else 0;

			private attribute eRank : Integer =
				if e == Exposure::E4 ? 4
				else if e == Exposure::E3 ? 3
				else if e == Exposure::E2 ? 2
				else if e == Exposure::E1 ? 1
				else 0;

			private attribute cRank : Integer =
				if c == Controllability::C3 ? 3
				else if c == Controllability::C2 ? 2
				else if c == Controllability::C1 ? 1
				else 0;

			private attribute total : Integer = sRank + eRank + cRank;

			return asil : ASIL =
				if s == Severity::S0 or e == Exposure::E0 or c == Controllability::C0 ? ASIL::QM
				else if total >= 10 ? ASIL::ASIL_D
				else if total == 9 ? ASIL::ASIL_C
				else if total == 8 ? ASIL::ASIL_B
				else if total == 7 ? ASIL::ASIL_A
				else ASIL::QM;
		}

		calc def AsilRank {
			doc /* Numeric ISO 26262 rank: QM=0, A=1, B=2, C=3, D=4. */
			in asil : ASIL;
			return rank : Integer =
				if asil == ASIL::ASIL_D ? 4
				else if asil == ASIL::ASIL_C ? 3
				else if asil == ASIL::ASIL_B ? 2
				else if asil == ASIL::ASIL_A ? 1
				else 0;
		}

		constraint def AsilDecompositionConstraint {
			doc /* Formal ISO 26262-9 Clause 5 algebraic + independence constraint: rank(A) + rank(B) >= rank(original) and independent. */
			in originalRank : Integer;
			in rankA : Integer;
			in rankB : Integer;
			in independent : Boolean;
			independent and rankA >= 0 and rankA <= 4 and rankB >= 0 and rankB <= 4 and (rankA + rankB >= originalRank)
		}

		part def ItemDefinition {
			doc /* System or element under ISO 26262-3 HARA assessment. */
			attribute itemVersion : String [0..1];
			attribute boundarySummary : String [0..1];
		}

		occurrence def MalfunctioningBehavior {
			doc /* Failure or unintended behavior of an item with respect to its design intent (ISO 26262-3 §6.4). */
			attribute failureMode : FailureModeCategory [0..1];
			attribute affectedFunction : String [0..1];
			attribute description : String [0..1];
		}

		occurrence def OperationalSituation {
			doc /* Scenario in which the vehicle is operating during a hazardous event (ISO 26262-3 §6.4). */
			attribute drivingScenario : String [0..1];
			attribute roadCondition : String [0..1];
			attribute exposure : Exposure [0..1];
		}

		occurrence def Hazard {
			doc /* Potential source of harm caused by malfunctioning behavior of the item. */
			attribute description : String [0..1];
		}

		occurrence def HazardousEvent {
			doc /* Relevant combination of an operational situation and a hazard with ASIL classification (ISO 26262-3 §6.4.2). */
			ref malfunction : MalfunctioningBehavior [0..1];
			ref situation : OperationalSituation [0..1];
			attribute severity : Severity;
			attribute exposure : Exposure;
			attribute controllability : Controllability;
			attribute asil : ASIL;
			attribute rationale : String [0..1];
		}

		connection def CausesHazard :> Causation {
			doc /* Causal link from a MalfunctioningBehavior (cause) to a Hazard or HazardousEvent (effect). */
			end malfunction : MalfunctioningBehavior [1..*] :>> theCause;
			end hazardousEvent : HazardousEvent [1..*] :>> theEffect;
		}

		analysis def HARAAnalysis {
			doc /* ISO 26262-3 Hazard Analysis and Risk Assessment case. */
			ref hazardousEvents : HazardousEvent [*];
			ref safetyGoals : SafetyGoal [*];
		}

		requirement def SafetyGoal {
			doc /* Top-level safety requirement attributed to the item for a hazardous event (ISO 26262-3 §6.4.4). */
			attribute asil : ASIL;
			attribute ftti : DurationValue [0..1];
			attribute safeState : String [0..1];
			attribute mitigatedHazard : String [0..1];
		}

		requirement def FunctionalSafetyRequirement {
			doc /* Functional Safety Requirement derived from a SafetyGoal (ISO 26262-4 §6). */
			attribute asil : ASIL;
			attribute decomposedFrom : ASIL [0..1];
			attribute allocatedFunction : String [0..1];
			attribute parentGoal : String [0..1];
		}

		requirement def TechnicalSafetyRequirement {
			doc /* Technical Safety Requirement refining a FunctionalSafetyRequirement (ISO 26262-4 §7). */
			attribute asil : ASIL;
			attribute decomposedFrom : ASIL [0..1];
			attribute allocatedElement : String [0..1];
			attribute diagnosticCoverageTarget : Real [0..1];
			attribute parentFsr : String [0..1];
		}

		metadata def Asil {
			doc /* Annotates any model element with its allocated (or decomposed) ASIL level. */
			attribute level : ASIL;
			attribute decomposedFrom : ASIL [0..1];
		}

		metadata def AsilDecomposition {
			doc /* Documents an ISO 26262-9 Clause 5 ASIL tailoring decomposition across independent elements. */
			attribute original : ASIL;
			attribute partA : ASIL;
			attribute partB : ASIL [0..1];
			attribute elementA : String [0..1];
			attribute elementB : String [0..1];
			attribute independent : Boolean default true;
			attribute rationale : String [0..1];
		}

		metadata def FreedomFromInterference {
			doc /* Documents an architectural Freedom From Interference (FFI) boundary or partitioning mechanism between elements. */
			attribute betweenA : String [0..1];
			attribute betweenB : String [0..1];
			attribute mechanism : String [0..1];
			attribute rationale : String [0..1];
		}

		metadata def FailureMode {
			doc /* Annotates a part, port, or action with FMEA/FMECA and FTA failure parameters. */
			attribute mode : String;
			attribute category : FailureModeCategory [0..1];
			attribute cause : String [0..1];
			attribute localEffect : String [0..1];
			attribute systemEffect : String [0..1];
			attribute detection : String [0..1];
			attribute severity : Integer [0..1];
			attribute occurrenceRating : Integer [0..1];
			attribute detectionRating : Integer [0..1];
			attribute fitRate : Real [0..1];
			attribute diagnosticCoverage : Real [0..1];
			attribute relatedHazard : String [0..1];
		}

		metadata def FaultTreeGate {
			doc /* Overrides the inferred FTA gate logic (AND / OR) on a system element or hazardous event. */
			attribute gate : FaultGateKind default FaultGateKind::OR;
			attribute rationale : String [0..1];
		}

		abstract occurrence malfunctioningBehaviors : MalfunctioningBehavior [*];
		abstract occurrence hazardousEvents : HazardousEvent [*];
		abstract requirement safetyGoals : SafetyGoal [*];
		abstract requirement functionalSafetyRequirements : FunctionalSafetyRequirement [*];
		abstract requirement technicalSafetyRequirements : TechnicalSafetyRequirement [*];

		metadata def <malfunction> MalfunctionMetadata :> SemanticMetadata {
			doc /* Semantic shorthand `#malfunction` for MalfunctioningBehavior occurrences. */
			ref :>> annotatedElement : SysML::Usage;
			ref :>> baseType = malfunctioningBehaviors meta SysML::Usage;
		}

		metadata def <hazardousEvent> HazardousEventMetadata :> SemanticMetadata {
			doc /* Semantic shorthand `#hazardousEvent` for HazardousEvent occurrences. */
			ref :>> annotatedElement : SysML::Usage;
			ref :>> baseType = hazardousEvents meta SysML::Usage;
		}

		metadata def <safetyGoal> SafetyGoalMetadata :> SemanticMetadata {
			doc /* Semantic shorthand `#safetyGoal` for SafetyGoal requirements. */
			ref :>> annotatedElement : SysML::RequirementUsage;
			ref :>> baseType = safetyGoals meta SysML::RequirementUsage;
		}

		metadata def <fsr> FsrMetadata :> SemanticMetadata {
			doc /* Semantic shorthand `#fsr` for FunctionalSafetyRequirement requirements. */
			ref :>> annotatedElement : SysML::RequirementUsage;
			ref :>> baseType = functionalSafetyRequirements meta SysML::RequirementUsage;
		}

		metadata def <tsr> TsrMetadata :> SemanticMetadata {
			doc /* Semantic shorthand `#tsr` for TechnicalSafetyRequirement requirements. */
			ref :>> annotatedElement : SysML::RequirementUsage;
			ref :>> baseType = technicalSafetyRequirements meta SysML::RequirementUsage;
		}
	}
}
