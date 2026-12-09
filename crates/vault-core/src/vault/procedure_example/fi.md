---
type: procedure
inputs: [asiakas]
---
Esimerkki, josta pääset alkuun: kokeile sitä valitsemalla ”…”-valikosta ”Käynnistä prosessi…” ja muokkaa sitten vaiheet omaan työhösi sopiviksi.

- [ ] Lähetä tervetuloviesti asiakkaalle {{asiakas}} @due(+1d)
- [ ] Tarvitaanko sopimus?
  - [ ] Kyllä → [[#Sopimus]]
  - [ ] Ei
- [ ] Sovi aloituspalaveri asiakkaan {{asiakas}} kanssa @due(+1w)

## Sopimus
- [ ] Laadi sopimus asiakkaalle {{asiakas}} @due(+3d)
