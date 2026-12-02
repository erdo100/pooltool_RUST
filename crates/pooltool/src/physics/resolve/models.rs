//! Port of pooltool/physics/resolve/models.py
//!
//! The model names of every resolver slot. The values are the `model:` keys
//! of `resolver.yaml`. Written by the contract (CONTRACT.md section 4.2).

crate::str_enum! {
    /// Ball-ball collision models.
    pub enum BallBallModel {
        FRICTIONLESS_ELASTIC = "frictionless_elastic",
        FRICTIONAL_INELASTIC_2D = "frictional_inelastic_2d",
        FRICTIONAL_INELASTIC_3D = "frictional_inelastic_3d",
        FRICTIONAL_MATHAVAN = "frictional_mathavan",
    }
}

crate::str_enum! {
    /// Ball-linear cushion collision models.
    pub enum BallLCushionModel {
        MATHAVAN_2010 = "mathavan_2010",
        HAN_2005 = "han_2005",
        IMPULSE_FRICTIONAL_INELASTIC_2D = "impulse_frictional_inelastic_2d",
        IMPULSE_FRICTIONAL_INELASTIC_3D = "impulse_frictional_inelastic_3d",
        STRONGE_COMPLIANT_2D = "stronge_compliant_2d",
        STRONGE_COMPLIANT_3D = "stronge_compliant_3d",
        UNREALISTIC = "unrealistic",
    }
}

crate::str_enum! {
    /// Ball-circular cushion collision models.
    pub enum BallCCushionModel {
        MATHAVAN_2010 = "mathavan_2010",
        HAN_2005 = "han_2005",
        IMPULSE_FRICTIONAL_INELASTIC_2D = "impulse_frictional_inelastic_2d",
        IMPULSE_FRICTIONAL_INELASTIC_3D = "impulse_frictional_inelastic_3d",
        STRONGE_COMPLIANT_2D = "stronge_compliant_2d",
        STRONGE_COMPLIANT_3D = "stronge_compliant_3d",
        UNREALISTIC = "unrealistic",
    }
}

crate::str_enum! {
    /// Ball-pocket "collision" models.
    pub enum BallPocketModel {
        CANONICAL = "canonical",
    }
}

crate::str_enum! {
    /// Stick-ball collision models.
    pub enum StickBallModel {
        INSTANTANEOUS_POINT_2D = "instantaneous_point_2d",
        INSTANTANEOUS_POINT_3D = "instantaneous_point_3d",
    }
}

crate::str_enum! {
    /// Ball-table collision models.
    pub enum BallTableModel {
        FRICTIONLESS_INELASTIC = "frictionless_inelastic",
        FRICTIONAL_INELASTIC = "frictional_inelastic",
    }
}

crate::str_enum! {
    /// Ball-off-table models.
    pub enum BallOffTableModel {
        FREEZE = "freeze",
    }
}

crate::str_enum! {
    /// Ball motion-transition models.
    pub enum BallTransitionModel {
        CANONICAL = "canonical",
    }
}
