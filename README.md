# uMLIP-Interactive Desktop: GUI for running simulations with universal machine learning interatomic potentials (uMLIPs)

uMLIP-Interactive Desktop is the installable version of **[uMLIP-Interactive](https://github.com/bracerino/uMLIP-Interactive)** for **Windows and Ubuntu**: compute energies, geometry optimization, phonons, elastic constants, equation of state (EOS), molecular dynamics (MD), virtual tensile tests and nudged elastic band (NEB) with universal machine-learning interatomic potentials (foundation models such as MACE, UMA, Orb, SevenNet, MatterSim, GRACE, CHGNet, NequIP, Allegro, Nequix, UPET, DPA, ALIGNN-FF, Prophet, HyFF, NEP via GPUMD), without writing code. Python, WSL or a terminal are not needed: **install it, tick the models you want, and calculate**.

> **Which version should I use?**
>
> | | |
> |---|---|
> | **This version (new, beta)** | Installer for Windows and Ubuntu, faster interface, calculations in a job queue |
> | **[Original version](https://github.com/bracerino/uMLIP-Interactive)** (Streamlit) | The version described in the article; installed with Python and pip |
> | **[Online version](https://umlip-interactive.streamlit.app)** | Nothing to install; generates standalone Python scripts for selected calculations |

![The whole sequence: load structures, calculate phonons in the interface, send a job, view its results](docs/images/demo.gif)

## Installation

Download the installer from **[Releases](../../releases)**.

**Windows 10 / 11**

1. Run **`uMLIP-Interactive-<version>-Setup.exe`**. Administrator rights are not needed.
2. The installer is not digitally signed, so Windows may show *"Windows protected your PC"*: click **More info → Run anyway**.

**Ubuntu / Debian**
```bash
sudo apt install ./umlip-interactive_<version>_amd64.deb
```

**First start:** the app opens in your browser. **Tick the models** you want and press install; Python and all packages are downloaded automatically, each model in its own environment, so their versions do not conflict. **Models** in the top bar adds or removes them later.

![Choosing the models](docs/images/models.png)

- **Disk space:** about 1.5–8 GB per model environment, depending on the model and on whether it is installed for CPU or GPU. An NVIDIA GPU is optional (needed for NEP).
- **NEP:** choose *With GPUMD* to run the calculations in the app. The app downloads what is missing and compiles [GPUMD](https://gpumd.org) for your graphics card (5 to 30 minutes, about 9 GB during the installation, 2 GB afterwards). On Ubuntu, `g++` has to be installed first (`sudo apt install g++`).
- **HyFF** is available on Linux only. **UMA** needs a free Hugging Face account and Meta's approval.
- **Update:** close the app and run the newer installer, on Windows into the same folder. The installed models are kept.
- **Closing:** the app ends by itself shortly after its last browser window is closed, unless a calculation is still running; the power button in the top bar ends it at once.

To build the app from the source code, see **[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)**.

## Functions

- **Single-point energy**
- **Geometry optimization**
- **Elastic properties**
- **Finite-temperature elastic properties**
- **Birch-Murnaghan EOS**
- **Phonons**
- **Genetic algorithm for finding energetically favorable atomic site configurations of substitutes/vacancies**
- **MD simulations (NVE, NVT, NPT)**, incl. a script for temperature/pressure sweeps
- **Virtual tensile test**
- **Nudged elastic band (NEB) calculations**
- **Energy grid scan**
- **Electronic density of states with PET-MAD-DOS**
- **Additional post-processing scripts** (average powder diffraction pattern, average structure from .xyz trajectory)

**Interactive interface for multiple input structure files** (POSCAR, CIF, LMP, XYZ with lattice), incl. **selective dynamics in POSCAR** files, preserving the set constraints for specific atoms. Every calculation can also be saved as a **standalone Python script** with the set settings: put it into a folder with your structures and run it, for instance on a cluster.

**New compared with the original version**

- **▶ Run as job:** every type of calculation runs from the interface in a queue, with a live log, plots and output files. Jobs continue when the browser is closed.
- **📂 Run in folder:** calculates all structures in a folder of your choice and saves the results there.
- **Viewer** for structures, trajectories, tables and plots.
- **Models sorted** by release date, by accuracy (CPS of [Matbench Discovery](https://matbench-discovery.materialsproject.org), for the models tested there) or by our recommendation.
- Three example structures, search (Ctrl+K), dark theme, live CPU/GPU load.

## How it looks

**1. The interface:** model and settings on the left, type of calculation and structures in the middle and on the right.

![The interface](docs/images/1-interface.png)

**2. Running directly in the interface** (here phonons): live output and progress.

![A calculation running in the interface](docs/images/2-running-in-the-interface.png)

**3. Or sending it as a job:** one click on *Run as job*; the results go to the folder shown below it.

![Sending a job](docs/images/3-run-as-job.png)

**4. The job runs separately,** in the *Jobs* window with its own log. Meanwhile you can prepare the next one or close the browser.

![The job running](docs/images/4-job-running.png)

**5. Finished:** plots, data and structures can be viewed or saved.

![Files of the finished job](docs/images/5-job-finished.png)

**Results and structures** can also be explored in the interface.

![Phonon dispersion and density of states](docs/images/results.png)

![Structure viewer](docs/images/viewer.png)

## References
- If you like the app, 📖 **please cite** the following work: **[Lebeda, M., Drahokoupil, J., Mazáčová, V., & Vlčák, P. (2026). Revealing interstitial energetics in Ti-23Nb-0.7Ta-2Zr gum metal base alloy via universal machine learning interatomic potentials. Journal of Materials Research and Technology, 41, 6766–6774.](https://doi.org/10.1016/j.jmrt.2026.02.204)**
- Please also 📖 cite the **[Atomic Simulation Environment (ASE)](https://doi.org/10.1088/1361-648X/aa680e)** and 📖 the employed uMLIP (tick **Citations & GitHub** in the right corner of the app to see the publications for each model).
- When using calculated phonons, please cite also **[Implementation strategies in phonopy and phono3py](https://doi.org/10.1088/1361-648X/acd831)**.

<details><summary>BibTeX</summary>

```bibtex
@article{Lebeda2026uMLIP,
  author  = {Lebeda, Miroslav and Drahokoupil, Jan and Maz\'{a}\v{c}ov\'{a}, Veronika and Vl\v{c}\'{a}k, Petr},
  title   = {Revealing interstitial energetics in {Ti-23Nb-0.7Ta-2Zr} gum metal base alloy via universal machine learning interatomic potentials},
  journal = {Journal of Materials Research and Technology},
  volume  = {41},
  pages   = {6766--6774},
  year    = {2026},
  doi     = {10.1016/j.jmrt.2026.02.204}
}
```
</details>

## Tutorials
The videos were recorded with the original version. The settings are the same; the appearance and the installation differ.

- 🎥 **Calculations within the interface [YouTube](https://youtu.be/xh98fQqKXaI?si=m0Hysd9dvZis0any)**
- 🎥 **Using the standalone generated Python script for the calculations [YouTube](https://youtu.be/w6hmvzC2J-8?si=9BYWJuUg7pohL1sw)**
- 🎥 **Calculating phonons [YouTube](https://www.youtube.com/watch?v=XG3N1fjijfA)**
- 🎥 **Running MD [YouTube](https://www.youtube.com/watch?v=dKhu1kIuGso)**
- 🎥 **Using genetic algorithm to obtain candidates for the low-energy distributions of point defects in crystal structure [YouTube](https://youtu.be/SXUsAsatyRQ?si=3MKPwuyHk7AtLNeK)**

## Supported uMLIPs
[MACE](https://github.com/ACEsuit/mace) (incl. MACE-MDP, MACE-POLAR-1, [uMOF](https://arxiv.org/abs/2608.28100) and the optional faster [TurboMACE](https://github.com/SMTG-Bham/TurboMACE) engine) ·
[CHGNet](https://github.com/CederGroupHub/chgnet) ·
[SevenNet](https://github.com/MDIL-SNU/SevenNet) ·
[Orb-v3](https://github.com/orbital-materials/orb-models) ·
[MatterSim](https://github.com/microsoft/mattersim) ·
[Nequix](https://github.com/atomicarchitects/nequix) ·
[Allegro](https://github.com/mir-group/allegro) ·
[NequIP](https://github.com/mir-group/nequip) ·
[UPET](https://github.com/lab-cosmo/pet-mad) ·
[GRACE](https://github.com/ICAMS/grace-tensorpotential) ·
[UMA (Meta FAIR)](https://github.com/facebookresearch/fairchem) ·
[DPA (DeePMD-kit)](https://github.com/deepmodeling/deepmd-kit) ·
[ALIGNN-FF](https://github.com/atomgptlab/alignn) ·
[Prophet (Kairos Materials)](https://github.com/kairosmaterial/prophet) ·
[HyFF (Tencent Hunyuan)](https://github.com/Tencent-Hunyuan/Hyra-results/tree/main/AI4Science/hyff) ·
[NEP in GPUMD](https://gpumd.org) (NEP89 and the other models from the GPUMD repository, or your own `nep.txt`)

Personal recommendation for the **maximum number of atoms** (for energies, geometry optimization) in a structure file: **below 1 000 - 10 000**.

## Contact
This version is new. If you spot a bug, or have a request for improvements or additional features, please let me know: **lebedmi2@cvut.cz**

Licence: [MIT](LICENSE). The models and their packages have their own licences.
