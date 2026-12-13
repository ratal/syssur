library package Traceability {
    library package SuspectLinks {
        doc /* Native SysML v2 traceability baseline and link review metadata for Suspect Links tracking. */
        private import ScalarValues::*;

        metadata def SuspectBaseline {
            doc /* Semantic baseline fingerprint and snapshot recorded on an upstream element. */
            attribute fingerprint : String;
            attribute baselineSummary : String;
            attribute baselinedAt : String;
            attribute baselinedBy : String;
        }

        metadata def LinkReview {
            doc /* Acknowledgement record verifying a downstream element against a drifted upstream fingerprint. */
            attribute upstreamSource : String;
            attribute linkKind : String;
            attribute verifiedFingerprint : String;
            attribute reviewer : String;
            attribute reviewedAt : String;
            attribute rationale : String;
        }
    }
}
