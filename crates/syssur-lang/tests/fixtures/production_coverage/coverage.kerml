package ProductionCoverage {
    class Base;
    class Specialized specializes Base;

    feature base : Base;
    feature copy : Base = base;
    succession first base then copy;
}
