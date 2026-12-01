# Prêts

Un prêt est un [actif](assets-and-valuations.md) de type « Prêt » : une dette, enregistrée en négatif, qui vient en déduction du patrimoine. On peut le valoriser à la main (le capital restant dû, de temps en temps), ou **renseigner ses conditions** : l'application calcule alors le capital restant dû échéance après échéance, prévoit la mensualité dans la trésorerie et la reconnaît dans les relevés.

## Les conditions

| Champ | Sens |
|---|---|
| Capital emprunté | Strictement positif |
| Taux annuel | En pourcentage, hors assurance, de 0 à 100 ; **taux fixe** |
| Durée | De 1 à 600 mois : le nombre d'échéances |
| Première échéance | Une date. Les suivantes tombent le même jour du mois, sans jamais sauter un mois : « le 31 » donne le 28 février (29 en année bissextile) |
| Assurance par mois | Facultative, positive. Elle s'ajoute au prélèvement sans changer le capital dû |
| Compte prélevé | Facultatif : un compte bancaire, dans la devise du prêt |
| Mot du libellé | Le mot que la banque écrit sur chaque prélèvement (« pret immo »). Obligatoire avec un compte, ignoré sans |

Les conditions s'enregistrent depuis la page du prêt (bouton « Renseigner les conditions », puis « Modifier les conditions »), sur une page à part (`/assets/{id}/loan`). « Retirer les conditions » ramène le prêt à une valorisation à la main.

## Le tableau d'amortissement

Une fonction pure (`loan::Loan::schedule`) déplie les échéances : intérêts, capital remboursé et capital restant dû après chacune.

- La **mensualité** est constante : `capital × t / (1 − (1 + t)⁻ⁿ)` avec `t` le taux mensuel (taux annuel / 12) et `n` la durée, arrondie au centime. À taux zéro, le capital est divisé en parts égales. Exemple : 200 000 € à 3,5 % sur 240 mois donnent 1 159,92 € par mois, assurance non comprise.
- Les **intérêts** d'une échéance sont le capital restant dû multiplié par `t`, arrondis au centime.
- La **dernière échéance** solde exactement le prêt : elle absorbe les arrondis.
- Le capital est dû à partir du **déblocage**, supposé un mois avant la première échéance.

## Le capital restant dû

Il se calcule (`service::loans`) et alimente le patrimoine, l'historique et le graphique, comme une valorisation : du déblocage jusqu'à aujourd'hui, une valeur après chaque échéance passée. **Rien n'est écrit en base** : les conditions suffisent, et les valeurs se recalculent à chaque lecture.

Une **valorisation saisie à la main l'emporte à sa date**, et le tableau repart de là : on la saisit pour un remboursement anticipé ou une renégociation (« Corriger le capital restant dû » sur la page du prêt). Les échéances qui suivent sont recalculées à partir de ce capital, sur leur nombre d'origine (la mensualité baisse), jusqu'à la saisie suivante. L'historique ne s'écrase jamais : supprimer la saisie ramène le tableau d'origine.

La page du prêt montre le capital restant dû, l'échéance en cours, le nombre d'échéances restantes avec la date de la dernière, les intérêts à venir, et le tableau complet (les lignes à venir sont atténuées).

## Prévisions et rapprochement

Un prêt avec un compte prélevé devient un **paiement prévu** (voir [Paiements prévus](payments.md)) que l'on ne gère pas dans la page Paiements : sortie d'argent sur le compte, mensualité plus assurance, du premier au dernier prélèvement, une marge nulle. Il passe donc par les mêmes rouages :

- il figure dans le **calendrier** des échéances, rapproché des opérations réelles (constaté, prévu, manquant) : un prélèvement refusé se voit ;
- il est exclu des suggestions de paiements détectés et des dépenses variables ;
- il nourrit les [prévisions](forecast.md) : la mensualité sort du compte ; en revanche, le **capital remboursé ne fait pas baisser le patrimoine projeté** (la dette diminue d'autant), seuls les intérêts et l'assurance l'appauvrissent ;
- ses échéances ne se corrigent pas une à une (sauter, changer le montant) : on modifie les conditions.

Le mot du libellé ne doit pas être celui d'un paiement prévu du même compte (ils se disputeraient les mêmes opérations) : l'enregistrement est refusé, avec le message qui le dit.

## Règles

- Seul un actif de type « Prêt » a des conditions. Un actif qui en a ne peut plus changer de devise ni de sens (comme avec une valorisation).
- Supprimer un prêt supprime ses conditions. Supprimer le compte prélevé garde le prêt, sans prélèvement ni rapprochement.
- Le capital restant dû se saisit toujours en positif.

## Limites

- **Taux fixe et mensualité constante** : un taux variable, un différé, des paliers ou une modulation des échéances ne se modélisent pas. On saisit alors une valorisation à la main : le tableau repart de là.
- Les remboursements anticipés partiels ne se déclarent pas comme tels : la valorisation saisie les fait entrer dans le calcul, et la durée d'origine est conservée (la mensualité baisse, la durée ne raccourcit pas).
- Le coût de l'assurance est une somme fixe par mois, sans dégressivité.
- Tout est en euros, comme le reste de l'application.
