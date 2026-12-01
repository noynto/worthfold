# Épargne (livrets)

Un livret est un [actif](assets-and-valuations.md) de type « Livret d'épargne », que l'on **valorise à la main** : la dernière valeur saisie est la référence. En renseignant ses **conditions** (taux, versement régulier, plafond), l'application estime ce qu'il devient entre deux saisies, le projette dans les [prévisions](forecast.md) et reconnaît le virement dans les relevés du compte d'origine.

## Les conditions

| Champ | Sens |
|---|---|
| Taux annuel | En pourcentage, de 0 à 100 |
| Plafond de dépôt | Facultatif, strictement positif. Les versements s'arrêtent quand il est atteint ; les intérêts, eux, le dépassent. Indépendant du plafond du [réglage de l'épargne](budget.md#versement-dépargne) |
| Versement par mois | Facultatif (zéro : aucun) |
| Jour du versement | De 1 à 31 ; dans un mois plus court, le dernier jour du mois |
| Compte d'origine | Facultatif : un compte bancaire, dans la devise du livret. Sans versement, ignoré |
| Mot du libellé | Le mot que la banque écrit sur le virement (« livret a »). Obligatoire avec un compte, ignoré sans |

Elles s'enregistrent depuis la page du livret (« Renseigner les conditions », puis « Modifier les conditions »), sur une page à part (`/assets/{id}/savings`). « Retirer les conditions » ramène le livret à une valorisation à la main.

## L'estimation

Une fonction pure (`savings::Savings::simulate`) part d'une valeur saisie (le **point de départ**) et déplie ce qui suit, jusqu'à la valeur saisie suivante, qui reprend la main :

- les **versements** réguliers, à leur date, dans la limite du plafond (un versement qui dépasserait est réduit à la place restante, puis plus rien) ;
- les **intérêts**, selon la règle des livrets réglementés (Livret A, LDDS, LEP) : calculés **par quinzaine** au taux proportionnel (`taux / 24`) sur le solde qui porte intérêt au début de la quinzaine, puis **ajoutés au livret le 31 décembre**. Un dépôt porte intérêt à partir de la quinzaine qui suit son jour : un dépôt du 5 dès le 16, un dépôt du 20 dès le 1er du mois suivant. Les intérêts versés portent eux-mêmes intérêt l'année suivante.

Le solde estimé suit la banque : il **n'inclut pas les intérêts déjà gagnés** mais pas encore versés. La page les montre à part (« 12,30 € d'intérêts gagnés, ajoutés au livret le 31 décembre »).

Comme pour un [prêt](loans.md), **rien n'est écrit en base** : les valeurs se recalculent à chaque lecture. L'estimation alimente le patrimoine, l'historique, le graphique et le budget (le livret de destination de l'épargne). Sans valeur saisie, rien n'est estimé : la page invite à saisir le solde. L'en-tête montre l'estimation quand elle a bougé depuis la dernière saisie (« Estimé d'après le solde saisi le … »).

## Prévisions et rapprochement

Un livret avec un versement et un compte d'origine devient un **paiement prévu** (voir [Paiements prévus](payments.md)) que l'on ne gère pas dans la page Paiements : sortie d'argent du compte d'origine, du montant du versement, une marge nulle, jusqu'à ce que le plafond l'arrête. Il passe par les mêmes rouages : calendrier des échéances rapproché des opérations (constaté, prévu, manquant), exclusion des suggestions et des dépenses variables, sortie du solde dans les [prévisions](forecast.md).

Dans les prévisions, **le versement n'appauvrit pas** : il sort du compte, mais le livret grossit d'autant. Les **intérêts versés** (le 31 décembre) **enrichissent**. Le patrimoine projeté en tient compte.

Le mot du libellé ne doit pas être celui d'un paiement prévu, d'un prêt ou d'un autre livret du même compte : l'enregistrement est refusé.

## Règles

- Seul un actif de type « Livret d'épargne » a des conditions. Un actif qui en a ne peut plus changer de devise ni de sens (comme avec une valorisation).
- Supprimer un livret supprime ses conditions. Supprimer le compte d'origine garde le livret, sans versement ni rapprochement.

## Limites

- **Taux fixe** : une révision du taux (février et août pour le Livret A) se saisit en modifiant les conditions ; l'estimation passée, elle, n'est pas recalculée avec l'ancien taux.
- L'estimation part du point de départ : les **intérêts gagnés avant lui dans l'année** sont ignorés (ils s'ajoutent à la banque le 31 décembre), et le solde saisi porte intérêt en entier dès la quinzaine suivante. Saisir le solde après le 31 décembre (intérêts versés) donne la meilleure base.
- Les retraits ne sont pas prévus : saisir le solde réel les prend en compte.
- Un livret non réglementé qui capitalise autrement (mensuellement) n'est pas modélisé.
- Tout est en euros, comme le reste de l'application.
