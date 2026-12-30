---
name: msplus-github
description: Use for MSPlus Git and GitHub work involving branches, commits, pull requests, reviews, or merges.
---

# GitHub pour MSPlus

- Vérifie le statut, le remote et la branche de base. Le dépôt est `T1WiLLi/MSPlus` et la base habituelle est `main`. Pars de `origin/main` à jour. Garde les changements locaux de William et vérifie le diff indexé avant chaque commit.
- Utilise une branche courte par changement, par exemple `fix/ddc-detection` ou `feat/tray-controls`. Fais des commits autonomes avec un titre impératif et concret, par exemple `Fix monitor detection after dock reconnect`. Garde les réglages locaux, les photos téléchargées et les journaux hors des commits.
- Pour les changements à l’application, vérifie la syntaxe avec Windows PowerShell 5.1. Pour un changement d’interface ou de démarrage, vérifie le lanceur avec `-DryRun`. Garde le C# intégré compatible C# 5. Demande l’accord de William avant un premier test de commutation réelle sur un seul écran.
- Résume dans la PR le problème, le changement visible, les vérifications exécutées et les tests matériels qui restent à faire. Utilise un brouillon si le changement est encore en cours. Vérifie la base et la branche source avant de publier.
- Quand William demande la fusion, vérifie les contrôles GitHub et les commentaires de revue pertinents. Privilégie le squash pour une PR qui représente un seul changement, et respecte la méthode demandée ou imposée par le dépôt. Vérifie la fusion sur GitHub et actualise la base locale sans perdre les changements en cours.
