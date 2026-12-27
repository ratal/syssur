package ProductionCoverage {
    doc /* Generated production-coverage fixture. */

    package Types {
        attribute def Distance;
        part def Component;
    }
    private import Types::*;
    alias PartAlias for Types::Component;

    dependency ComponentContract from PartAlias to Types::Component;

    part def DefinitionOwner {
        attribute travel : Types::Distance [1];
    }
    part instanceA : DefinitionOwner;
    part instanceB : DefinitionOwner;

    connection link connect instanceA to instanceB;
    allocate DefinitionOwner to instanceA;
}
