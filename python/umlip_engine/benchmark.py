"""Accuracy of the models in one common test: Matbench Discovery.

https://matbench-discovery.materialsproject.org, MIT licence, state of 2026-12-17.
CPS, the combined performance score of its leaderboard (0 to 1, higher is better):
0.5 F1 (which crystals are stable) + 0.4 (1 - kSRME / 2) (heat conductivity, so
phonons) + 0.1 RMSD AUC (relaxed geometries).

Only the very checkpoint that was tested is listed. Models for molecules, for
other functionals and those nobody has submitted have no value.
"""
import re

# start of the name in the menu: (F1, kSRME, RMSD AUC)
TESTED = {
    "MACE-MP-0 (medium)": (0.668, 0.6823, 0.6422),
    "MACE-MPA-0 (medium)": (0.857, 0.4123, 0.7294),
    "UPET PET-OAM (XL)": (0.930, 0.1192, 0.8261),
    "CHGNet-0.3.0": (0.611, 1.7167, 0.6160),
    "SevenNet-0": (0.727, 0.7620, 0.6686),
    "SevenNet-L3I5": (0.763, 0.5496, 0.6686),
    "SevenNet-MF-OMPA (MPA": (0.906, 0.3171, 0.7781),
    "MatterSim-v1.0.0-5M": (0.868, 0.5745, 0.7411),
    "ORB-v2": (0.885, 1.7338, 0.6900),
    "Nequix-MP-1-PFT": (0.750, 0.3066, 0.6817),
    "Nequix-MP-1 (": (0.753, 0.4461, 0.6828),
    "Allegro-OAM-L": (0.899, 0.3186, 0.7822),
    "Allegro-MP-L": (0.753, 0.5039, 0.7026),
    "NequIP-OAM-XL": (0.911, 0.1252, 0.8020),
    "NequIP-OAM-L": (0.898, 0.1657, 0.7819),
    "NequIP-MP-L": (0.765, 0.4659, 0.6856),
    "GRACE-1L-OAM": (0.829, 0.5166, 0.7387),
    "GRACE-2L-OAM": (0.886, 0.2943, 0.7685),
    "GRACE-2L-OMAT-large-ft-AM": (0.889, 0.1688, 0.7845),
    "GRACE-2L-MP-r6": (0.690, 0.5255, 0.6600),
    "HyFF Mat-Pro V1.5": (0.940, 0.0800, 0.8328),
    "HyFF Mat-Flash V1.5": (0.843, 0.5135, 0.7310),
    "Prophet-OAME-MBD": (0.933, 0.0648, 0.8147),
}


def score(model):
    for name, (f1, kappa, rmsd) in TESTED.items():
        if model.startswith(name):
            return 0.5 * f1 + 0.4 * (1 - kappa / 2) + 0.1 * rmsd
    return None
