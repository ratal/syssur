library package RequirementsEngineering {
    doc
    /*
     * Native Syssur Requirements Engineering library providing configurable
     * requirement ID numbering schemes (`@IdScheme`) and domain glossary entries
     * (`@GlossaryTerm`) for textual analysis and constraint formalization.
     */

    private import ScalarValues::*;

    metadata def IdScheme {
        doc /* Configures automatic requirement numbering on a package (`prefix`, `padWidth`, `separator`, `hierarchical`). */
        attribute prefix : String;
        attribute padWidth : Integer [0..1];
        attribute separator : String [0..1];
        attribute hierarchical : Boolean [0..1];
    }

    metadata def GlossaryTerm {
        doc /* Defines a canonical domain term, aliases, semantic binding (`bindsTo`), and unit for requirement formalization. */
        attribute termName : String;
        attribute aliases : String [0..1];
        attribute termDefinition : String [0..1];
        attribute bindsTo : String [0..1];
        attribute unitSymbol : String [0..1];
        attribute category : String [0..1];
    }
}
