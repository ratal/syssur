package SysMLv1Library {
    doc /*
     * The SysMLv1Library defines library elements and metadata for
     * SysML elements which cannot mapped to a SysML v2 element.
     */

    action def AddValueAction {
        in insertAt : ScalarValues::Natural [0..1];
        in value : ScalarValues::Integer;
        in isReplaceAll : ScalarValues::Boolean = false;
        in target;

        if not isReplaceAll {
            if insertAt == * {
                assign target := SequenceFunctions::including(target, value);
            } else {
                assign target :=
                    SequenceFunctions::includingAt(target, value, insertAt);
            }
        } else {
            target := value;
        }
    }

    action def AddStructuralFeatureValueAction :> AddValueAction {
        in object;
    }

    action def RemoveVariableValueAction :> Actions::AssignmentAction {
        in removeAt: ScalarValues::Integer [0..1];
        in value : ScalarValues::Integer;
        in isRemoveDuplicates : ScalarValues::Boolean = false;
        in variable;

        // isRemoveDuplicates not covered yet
        if isRemoveDuplicates {
            if removeAt {
                assign variable :=
                    SequenceFunctions::excludingAt(variable, value, removeAt);
            } else {
                assign variable := SequenceFunctions::excluding(variable, value);
            }
        }
    }

    metadata def ActivityEdgeData {
        doc /* Metadata definition for UML::ActivityEdge::weight property */
        attribute weight : ScalarValues::Natural;
    }

    metadata def AssociationData {
        doc /* Metadata definition for
         * UML::StructuredClassifiers::Association::isDerived property mapping
         */
        attribute isDerived : ScalarValues::Boolean;
    }

    metadata def BlockData {
        doc /* Metadata definition for
         * SysML::Blocks::Block::isEncapsulated property
         */
        attribute isEncapsulated : ScalarValues::Boolean;
    }

    metadata def ElementGroupData {
        doc /* Metadata definition for the criterion
         * of a SysML::ModelElements::ElementGroup
         */
        attribute criterion : ScalarValues::String;
    }

    metadata def ModelData :> PackageData {
        doc /* Metadata definition for the UML::Model::viewpoint property */
        :> annotatedElement : SysML::Package;
        attribute 'viewpoint' : ScalarValues::String;
    }

    metadata def PackageData {
        doc /* Metadata definition for the UML::Package::URI property */
        :> annotatedElement : SysML::Package;
        attribute URI : ScalarValues::String;
    }

    metadata def ParameterSetData {
        doc /* Metadata definition for tagging parameters
         * mapped from a UML::ParameterSet
         */
        attribute isParameterSet : ScalarValues::Boolean;
    }

    metadata def PortData {
        doc /* Metadata definition for tagging SysML v2 ports
         * mapped from a SysML::Ports&Flows::FullPort element
         */
        :> annotatedElement : SysML::PartUsage;
        attribute isFullPort : ScalarValues::Boolean;
    }

    metadata def ProbabilityData {
        doc /* Metadata definition for SysML::Activities::Probability stereotype */
        attribute probability : ScalarValues::Real;
    }

    metadata def RateData {
        doc /* Metadata definition for SysML::Activities::Rate and
         * specialized Discrete and Continuous stereotypes
         */
        :> annotatedElement : SysML::PartUsage;
        part rate;
        attribute isDiscrete : ScalarValues::Boolean;
        attribute isConcrete : ScalarValues::Boolean;
    }

    metadata def RefineData {
        doc /* Metadata definition for tagging SysML v2 dependencies
         * mapped from a SysML::Requirements::Refine relationship
         */
        :> annotatedElement : SysML::Dependency;
        attribute isRefine : ScalarValues::Boolean;
    }

    metadata def StakeholderData {
        doc /* Metadata definition for tagging SysML v2 item definitions
         * mapped from a SysML::ModelElements::Stakeholder element
         */
        :> annotatedElement : SysML::ItemDefinition;
        attribute isStakeholder : ScalarValues::Boolean;
    }

    metadata def traceData {
        doc /* Metadata definition for tagging SysML v2 dependencies
         * mapped from a SysML::Requirements::Trace relationship
         */
        :> annotatedElement : SysML::Dependency;
        attribute isTrace : ScalarValues::Boolean;
    }

    metadata def ViewpointData {
        doc /* Metadata definition for SysML::ModelElements::Viewpoint properties */
        attribute languages [0..*] : ScalarValues::String;
        attribute presentations [0..*] : ScalarValues::String;
    }

    package Enumerations {
        enum def ControlValueKind {
            doc /* The ControlValueKind enumeration is a type for
             * treating control values as data and for UML control pins.
             */
            enum disable;
            enum enable;
        }
    }
}
