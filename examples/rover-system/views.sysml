package RoverViews {
    private import RoverSystem::*;
    private import Power::*;
    private import ChassisPkg::*;

    view StructuralBreakdown {
        expose RoverSystem::**;
        expose ChassisPkg::**;
    }

    view PowerInterfaceView {
        expose Power::**;
    }
}
