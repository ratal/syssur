library package AutomotiveCybersecurity {
	doc
	/*
	 * Native Syssur automotive cybersecurity libraries compliant with ISO/SAE 21434
	 * and UNECE R155 Cyber Security Management System (CSMS) Annex 5.
	 */

	library package ISO21434 {
		doc
		/*
		 * ISO/SAE 21434 Automotive Cybersecurity engineering library for SysML v2.
		 *
		 * Supports asset identification & CIA/authenticity properties, DamageScenario
		 * impact rating (Safety/Financial/Operational/Privacy with ISO 26262 bridge),
		 * ThreatScenario (STRIDE + UNECE R155 Annex 5), AttackPath / AttackStep (MITRE CWE
		 * + 5-factor Attack Potential feasibility), Risk Value (1..5), CAL (1..4), and
		 * CybersecurityGoal / CybersecurityControl traceability.
		 */

		private import ScalarValues::*;
		public import CausationConnections::*;
		private import Metaobjects::SemanticMetadata;

		enum def CyberProperty {
			doc /* Cybersecurity properties protected on a vehicle asset. */
			Confidentiality;
			Integrity;
			Availability;
			Authenticity;
			NonRepudiation;
			Authorization;
		}

		enum def StrideCategory {
			doc /* STRIDE threat modeling classification. */
			Spoofing;
			Tampering;
			Repudiation;
			InformationDisclosure;
			DenialOfService;
			ElevationOfPrivilege;
		}

		enum def ImpactLevel {
			doc /* ISO/SAE 21434 Clause 15 impact rating scale (S/F/O/P). */
			Negligible;
			Moderate;
			Major;
			Severe;
		}

		enum def FeasibilityLevel {
			doc /* ISO/SAE 21434 Attack Feasibility Rating scale. */
			VeryLow;
			Low;
			Medium;
			High;
		}

		enum def RiskTreatment {
			doc /* ISO/SAE 21434 Clause 15.8 risk treatment decision. */
			Avoid;
			Reduce;
			Share;
			Retain;
		}

		enum def CyberAssuranceLevel {
			doc /* Cybersecurity Assurance Level (ISO/SAE 21434 Annex E). */
			QM;
			CAL_1;
			CAL_2;
			CAL_3;
			CAL_4;
		}

		enum def UneceR155Category {
			doc /* UNECE Regulation No. 155 Annex 5 Part A threat categories (4.3.1 .. 4.3.7). */
			BackendServers_4_3_1;
			CommunicationChannels_4_3_2;
			UpdateProcedures_4_3_3;
			HumanActions_4_3_4;
			ExternalConnectivity_4_3_5;
			VehicleDataCode_4_3_6;
			PotentialVulnerabilities_4_3_7;
		}

		enum def ElapsedTime {
			doc /* ISO/SAE 21434 Annex G Elapsed Time factor. */
			LessThanOneDay;
			LessThanOneWeek;
			LessThanOneMonth;
			LessThanSixMonths;
			MoreThanSixMonths;
		}

		enum def ExpertiseLevel {
			doc /* ISO/SAE 21434 Annex G Specialist Expertise factor. */
			Layman;
			Proficient;
			Expert;
			MultipleExperts;
		}

		enum def KnowledgeLevel {
			doc /* ISO/SAE 21434 Annex G Knowledge of the Item/Component factor. */
			Public;
			Restricted;
			Confidential;
			StrictlyConfidential;
		}

		enum def WindowOfOpportunity {
			doc /* ISO/SAE 21434 Annex G Window of Opportunity factor. */
			Unlimited;
			Easy;
			Moderate;
			Difficult;
		}

		enum def EquipmentLevel {
			doc /* ISO/SAE 21434 Annex G Equipment required factor. */
			Standard;
			Specialized;
			Bespoke;
			MultipleBespoke;
		}

		enum def AttackGateKind {
			doc /* Logic gate combining multiple attack steps in an attack tree. */
			AND;
			OR;
		}

		part def CyberAsset {
			doc /* Identified cybersecurity asset (ECU, gateway, interface, key store, or data flow endpoint). */
			attribute assetId : String [0..1];
			attribute protectedProperties : String [0..1];
			attribute entryPoint : Boolean default false;
			attribute linkedSafetyItem : String [0..1];
			attribute description : String [0..1];
		}

		occurrence def DamageScenario {
			doc /* Adverse consequence upon compromise of a cybersecurity asset (ISO 21434 Clause 15.3). */
			attribute targetAsset : String [0..1];
			attribute compromisedProperty : CyberProperty [0..1];
			attribute safetyImpact : ImpactLevel [0..1];
			attribute financialImpact : ImpactLevel [0..1];
			attribute operationalImpact : ImpactLevel [0..1];
			attribute privacyImpact : ImpactLevel [0..1];
			attribute linkedHazard : String [0..1];
			attribute consequenceSummary : String [0..1];
		}

		occurrence def ThreatScenario {
			doc /* Targeted attack objective with STRIDE, UNECE R155 mapping, and risk parameters. */
			attribute targetAsset : String [0..1];
			attribute targetDamage : String [0..1];
			attribute stride : StrideCategory;
			attribute uneceR155 : UneceR155Category [0..1];
			attribute cweId : String [0..1];
			attribute safetyImpact : ImpactLevel [0..1];
			attribute financialImpact : ImpactLevel [0..1];
			attribute operationalImpact : ImpactLevel [0..1];
			attribute privacyImpact : ImpactLevel [0..1];
			attribute feasibility : FeasibilityLevel [0..1];
			attribute elapsedTime : ElapsedTime [0..1];
			attribute expertise : ExpertiseLevel [0..1];
			attribute knowledge : KnowledgeLevel [0..1];
			attribute windowOfOpportunity : WindowOfOpportunity [0..1];
			attribute equipment : EquipmentLevel [0..1];
			attribute treatment : RiskTreatment [0..1];
			attribute controlName : String [0..1];
			attribute cal : CyberAssuranceLevel [0..1];
			attribute rationale : String [0..1];
		}

		action def AttackStep {
			doc /* Atomic attack step linked to MITRE CWE and Attack Potential factors. */
			attribute cweId : String [0..1];
			attribute targetAsset : String [0..1];
			attribute elapsedTime : ElapsedTime [0..1];
			attribute expertise : ExpertiseLevel [0..1];
			attribute knowledge : KnowledgeLevel [0..1];
			attribute windowOfOpportunity : WindowOfOpportunity [0..1];
			attribute equipment : EquipmentLevel [0..1];
			attribute mitigatedBy : String [0..1];
		}

		occurrence def AttackPath {
			doc /* Attack path or subtree combining steps toward a threat scenario. */
			attribute targetThreat : String [0..1];
			attribute cweId : String [0..1];
			attribute gate : AttackGateKind [0..1];
			attribute stepsSummary : String [0..1];
			attribute mitigatedBy : String [0..1];
		}

		connection def ExploitsWeakness :> Causation {
			doc /* Causal link from an attack step or threat to a damage scenario or asset. */
		}

		requirement def CybersecurityGoal {
			doc /* Top-level cybersecurity requirement derived to mitigate high-risk threat scenarios. */
			attribute cal : CyberAssuranceLevel;
			attribute mitigatedThreat : String [0..1];
			attribute uneceR155 : UneceR155Category [0..1];
		}

		requirement def CybersecurityRequirement {
			doc /* Detailed cybersecurity technical/concept requirement allocated to an element. */
			attribute cal : CyberAssuranceLevel [0..1];
			attribute allocatedElement : String [0..1];
			attribute parentCyberGoal : String [0..1];
		}

		part def CybersecurityControl {
			doc /* Architectural or cryptographic countermeasure (HSM, SecOC, TLS, Firewall, Secure Boot). */
			attribute mechanism : String [0..1];
			attribute mitigatedThreat : String [0..1];
			attribute mitigatedCwe : String [0..1];
			attribute uneceR155 : UneceR155Category [0..1];
			attribute riskReduction : Integer [0..1];
		}

		metadata def Asset {
			doc /* Marks a part or port as an ISO 21434 cybersecurity asset / external entry point. */
			attribute assetName : String [0..1];
			attribute properties : String [0..1];
			attribute entryPoint : Boolean default false;
			attribute linkedSafetyItem : String [0..1];
		}

		metadata def Threat {
			doc /* Annotates a model element or port with an ISO 21434 threat scenario. */
			attribute stride : StrideCategory;
			attribute uneceR155 : UneceR155Category [0..1];
			attribute cweId : String [0..1];
			attribute targetAsset : String [0..1];
			attribute linkedHazard : String [0..1];
			attribute safetyImpact : ImpactLevel [0..1];
			attribute financialImpact : ImpactLevel [0..1];
			attribute operationalImpact : ImpactLevel [0..1];
			attribute privacyImpact : ImpactLevel [0..1];
			attribute elapsedTime : ElapsedTime [0..1];
			attribute expertise : ExpertiseLevel [0..1];
			attribute knowledge : KnowledgeLevel [0..1];
			attribute windowOfOpportunity : WindowOfOpportunity [0..1];
			attribute equipment : EquipmentLevel [0..1];
			attribute feasibility : FeasibilityLevel [0..1];
			attribute treatment : RiskTreatment [0..1];
			attribute controlName : String [0..1];
			attribute rationale : String [0..1];
		}

		metadata def AttackVector {
			doc /* Annotates a part, action, or connection with an attack step (CWE + Attack Potential). */
			attribute cweId : String [0..1];
			attribute gate : AttackGateKind [0..1];
			attribute elapsedTime : ElapsedTime [0..1];
			attribute expertise : ExpertiseLevel [0..1];
			attribute knowledge : KnowledgeLevel [0..1];
			attribute windowOfOpportunity : WindowOfOpportunity [0..1];
			attribute equipment : EquipmentLevel [0..1];
			attribute mitigatedBy : String [0..1];
			attribute description : String [0..1];
		}

		metadata def CyberControl {
			doc /* Documents a cybersecurity control implemented on a part, interface, or action. */
			attribute mechanism : String;
			attribute mitigatedThreat : String [0..1];
			attribute mitigatedCwe : String [0..1];
			attribute uneceR155 : UneceR155Category [0..1];
			attribute riskReduction : Integer [0..1];
		}

		metadata def CAL {
			doc /* Annotates a model element with its ISO 21434 Cybersecurity Assurance Level. */
			attribute level : CyberAssuranceLevel;
			attribute rationale : String [0..1];
		}

		abstract part cyberAssets : CyberAsset [*];
		abstract occurrence damageScenarios : DamageScenario [*];
		abstract occurrence threatScenarios : ThreatScenario [*];
		abstract occurrence attackPaths : AttackPath [*];
		abstract requirement cybersecurityGoals : CybersecurityGoal [*];
		abstract part cybersecurityControls : CybersecurityControl [*];

		metadata def <asset> AssetMetadata :> SemanticMetadata {
			doc /* Semantic shorthand `#asset` for CyberAsset parts. */
			ref :>> annotatedElement : SysML::PartUsage;
			ref :>> baseType = cyberAssets meta SysML::PartUsage;
		}

		metadata def <damageScenario> DamageScenarioMetadata :> SemanticMetadata {
			doc /* Semantic shorthand `#damageScenario` for DamageScenario occurrences. */
			ref :>> annotatedElement : SysML::Usage;
			ref :>> baseType = damageScenarios meta SysML::Usage;
		}

		metadata def <threatScenario> ThreatScenarioMetadata :> SemanticMetadata {
			doc /* Semantic shorthand `#threatScenario` for ThreatScenario occurrences. */
			ref :>> annotatedElement : SysML::Usage;
			ref :>> baseType = threatScenarios meta SysML::Usage;
		}

		metadata def <attackPath> AttackPathMetadata :> SemanticMetadata {
			doc /* Semantic shorthand `#attackPath` for AttackPath occurrences. */
			ref :>> annotatedElement : SysML::Usage;
			ref :>> baseType = attackPaths meta SysML::Usage;
		}

		metadata def <cyberGoal> CyberGoalMetadata :> SemanticMetadata {
			doc /* Semantic shorthand `#cyberGoal` for CybersecurityGoal requirements. */
			ref :>> annotatedElement : SysML::RequirementUsage;
			ref :>> baseType = cybersecurityGoals meta SysML::RequirementUsage;
		}

		metadata def <cyberControl> CyberControlMetadata :> SemanticMetadata {
			doc /* Semantic shorthand `#cyberControl` for CybersecurityControl parts. */
			ref :>> annotatedElement : SysML::PartUsage;
			ref :>> baseType = cybersecurityControls meta SysML::PartUsage;
		}
	}
}
