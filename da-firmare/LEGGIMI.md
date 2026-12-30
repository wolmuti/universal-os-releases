# Aggiornamenti da firmare

Quando `aggiornamento.txt` arriva qui, nel ramo `main`, parte la procedura **Firma aggiornamento**:

1. controlla che la release su GitHub contenga proprio i file indicati;
2. aspetta l'ok di chi custodisce la chiave (scheda **Actions**, poi **Review deployments**);
3. firma, verifica la firma con `firma/chiave-pubblica.txt` e mette i due file nella radice. Da quel momento Universal OS vede l'aggiornamento.

La chiave privata e la sua password stanno solo nei segreti dell'ambiente `firma`.

---

When `aggiornamento.txt` lands here on `main`, the **Firma aggiornamento** workflow checks it against the GitHub release, waits for the key holder's approval, signs it, verifies the signature and publishes both files to the repository root.
