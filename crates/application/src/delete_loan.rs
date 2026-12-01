use std::sync::Arc;

use asset::AssetProvider;
use loan::LoanProvider;
use shared::AssetId;

use crate::{NOT_FOUND, UseCaseError};

pub struct DeleteLoan {
    pub asset_provider: Arc<dyn AssetProvider>,
    pub loan_provider: Arc<dyn LoanProvider>,
}

pub struct Command {
    pub asset_id: AssetId,
}

pub struct Output {
    pub name: String,
}

impl DeleteLoan {
    /// Retire les conditions d'un prêt : il redevient un prêt que l'on valorise à la main. Les valorisations saisies
    /// restent ; seules celles que le tableau calculait disparaissent.
    pub async fn handle(&self, command: Command) -> Result<Output, UseCaseError> {
        let asset = self
            .asset_provider
            .read(&command.asset_id)
            .await?
            .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?;
        self.loan_provider.delete(&asset.id).await?;
        Ok(Output { name: asset.name })
    }
}
